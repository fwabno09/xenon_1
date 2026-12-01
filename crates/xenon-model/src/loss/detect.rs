//! The detector: every difference between two packages, each either
//! explained by the op that was applied or reported as a loss.

use super::contracts::contract_covers;
use super::diff::{diff_element, emit_inserted_subtree, Delta};
use super::op_kind::EditOpKind;
use super::splice::{locate_spliced_child_by_position, run_is_half_of};
use super::target::{
    find_by_tag_suffix, find_direct_group_child, find_paragraph_in_shape, find_shape_container,
    find_shape_node, resolve_target_path,
};
use super::tree_helpers::{
    child_paths, container_children_multiset_equal,
    container_children_multiset_equal_with_group_unwrapped, element_children,
    element_inner_content, element_outer_content, eq_bytes, has_tag, root_path, same_tag_sequence,
    splice_group_children_into_sp_tree, tag_name, ungroup_child_delta_conforms,
};
use super::types::{
    DeltaKind, EditTarget, LossDetectError, LossRow, LossSummary, Side, PACKAGE_LEVEL,
};
use xenon_opc::container::{
    read_inventory, read_member_bytes, read_member_raw_bytes, MemberEntry, OpcLimits, PartInventory,
};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

/// SPEC-03 Algorithm IO-A4, App K B.20's own recipe, against this engine's
/// current part-granularity write primitives — see the module doc comment
/// for the full normative citation, this module's own narrowing of it, and
/// why this signature differs from the originally suggested one.
///
/// `touched_part` uses the same normalized form (leading `/`)
/// [`crate::edit`]'s own `part_name` parameter and
/// [`xenon_opc::container::MemberEntry::part_name`] both use --
/// [`ObjectId::derive_shape`](crate::object_id::ObjectId::derive_shape)'s own B.4 formula hashes this exact string,
/// so passing the same value the original edit call used is required for
/// `target` resolution to succeed, not merely convention.
///
/// `target: None` skips per-delta contract matching entirely (every delta
/// found within `touched_part` lands in `unexplained`) — see the module
/// doc comment's "Deliberate deviations" section for the one real caller
/// this serves (`assert_only_named_part_changed`'s own delegation).
///
/// # Errors
/// See [`LossDetectError`]'s own per-variant doc comments.
pub fn detect_losses(
    before_pptx_bytes: &[u8],
    after_pptx_bytes: &[u8],
    touched_part: &str,
    target: Option<EditTarget>,
    applied_ops: &[EditOpKind],
) -> Result<LossSummary, LossDetectError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();

    let before_inv = read_inventory(before_pptx_bytes, &opc_limits).map_err(|error| {
        LossDetectError::Container {
            side: Side::Before,
            error,
        }
    })?;
    let after_inv = read_inventory(after_pptx_bytes, &opc_limits).map_err(|error| {
        LossDetectError::Container {
            side: Side::After,
            error,
        }
    })?;

    let before_touched = before_inv
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(touched_part))
        .ok_or_else(|| LossDetectError::PartNotFound {
            side: Side::Before,
            name: touched_part.to_string(),
        })?;
    let after_touched = after_inv
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(touched_part))
        .ok_or_else(|| LossDetectError::PartNotFound {
            side: Side::After,
            name: touched_part.to_string(),
        })?;

    // Steps 2-3 (part-set join, common-part byte compare), narrowed to
    // this engine's part-granularity write primitives — see the module
    // doc comment. Every row this produces is unexplained by construction
    // (no EditOpKind contract in this module ever covers a structural
    // package-level change or a part other than touched_part).
    let mut unexplained = Vec::new();
    check_other_parts(
        before_pptx_bytes,
        &before_inv,
        after_pptx_bytes,
        &after_inv,
        &opc_limits,
        touched_part,
        &mut unexplained,
    )?;

    // The touched part's own structural diff.
    let before_bytes =
        read_member_bytes(before_pptx_bytes, before_touched, &opc_limits).map_err(|error| {
            LossDetectError::Container {
                side: Side::Before,
                error,
            }
        })?;
    let after_bytes =
        read_member_bytes(after_pptx_bytes, after_touched, &opc_limits).map_err(|error| {
            LossDetectError::Container {
                side: Side::After,
                error,
            }
        })?;

    let before_tree =
        RawTree::parse(&before_bytes.bytes, &xml_limits).map_err(|error| LossDetectError::Xml {
            side: Side::Before,
            part: touched_part.to_string(),
            error,
        })?;
    let after_tree =
        RawTree::parse(&after_bytes.bytes, &xml_limits).map_err(|error| LossDetectError::Xml {
            side: Side::After,
            part: touched_part.to_string(),
            error,
        })?;

    // EditOpKind::ShapesReordered's own pre-check, BEFORE the generic
    // diff_element walk below ever runs -- see that variant's own doc
    // comment, and the module doc comment's "closes the z-order obstacle"
    // paragraph, for the full soundness argument this establishes. For
    // every ShapesReordered op among applied_ops whose moved shape's own
    // immediate-parent container resolves on BOTH sides and whose direct
    // children form the same byte-span multiset on both sides
    // (container_children_multiset_equal), that container's own
    // BEFORE-tree node index is recorded here so diff_element skips
    // descending into its children entirely -- an op whose container does
    // not resolve, or whose multiset check fails, contributes nothing to
    // this list, so the ordinary walk covers it exactly as it would with no
    // ShapesReordered op present at all (the honest, unexplained-loss
    // answer for a genuine concurrent edit).
    let mut suppress_children_of: Vec<usize> = Vec::new();
    for op in applied_ops {
        if let EditOpKind::ShapesReordered { shape_id } = op {
            if let (Some((b_container, _)), Some((a_container, _))) = (
                find_shape_container(&before_tree, touched_part, *shape_id),
                find_shape_container(&after_tree, touched_part, *shape_id),
            ) {
                if container_children_multiset_equal(
                    &before_tree,
                    b_container,
                    &after_tree,
                    a_container,
                ) {
                    suppress_children_of.push(b_container);
                }
            }
        }
    }

    // EditOpKind::ShapesGrouped's own pre-check, same shape as
    // ShapesReordered's own just above but TWO-LEVEL -- see that variant's
    // own doc comment for the full soundness argument. For every
    // ShapesGrouped op among applied_ops whose fresh group node resolves in
    // the AFTER tree (by group_id, restricted to p:spTree's own DIRECT
    // children -- group_shapes_and_reserialize's own v1 boundary, never
    // nested), whose own non-wrapper child count matches shape_ids.len(),
    // and whose "unwrap the group back into its own children" virtual
    // multiset equals p:spTree's own BEFORE direct-children multiset
    // (container_children_multiset_equal_with_group_unwrapped),
    // p:spTree's own BEFORE-tree node index is recorded the same way --
    // an op whose group node does not resolve, whose count mismatches, or
    // whose multiset check fails contributes nothing, so the ordinary walk
    // covers it exactly as it would with no ShapesGrouped op present at all.
    for op in applied_ops {
        if let EditOpKind::ShapesGrouped {
            shape_ids,
            group_id,
        } = op
        {
            if let (Some((b_sp_tree, _)), Some((a_sp_tree, _))) = (
                find_by_tag_suffix(
                    &before_tree,
                    before_tree.root_index(),
                    &root_path(&before_tree),
                    b"spTree",
                ),
                find_by_tag_suffix(
                    &after_tree,
                    after_tree.root_index(),
                    &root_path(&after_tree),
                    b"spTree",
                ),
            ) {
                if let Some(a_group_node) =
                    find_direct_group_child(&after_tree, a_sp_tree, touched_part, *group_id)
                {
                    let moved_count = element_children(&after_tree, a_group_node)
                        .iter()
                        .filter(|&&gc| {
                            !(has_tag(&after_tree, gc, b"p:nvGrpSpPr")
                                || has_tag(&after_tree, gc, b"p:grpSpPr"))
                        })
                        .count();
                    if moved_count == shape_ids.len()
                        && container_children_multiset_equal_with_group_unwrapped(
                            &before_tree,
                            b_sp_tree,
                            &after_tree,
                            a_sp_tree,
                            a_group_node,
                        )
                    {
                        suppress_children_of.push(b_sp_tree);
                    }
                }
            }
        }
    }

    // EditOpKind::ShapesUngrouped's own precheck, same slot as
    // ShapesReordered's/ShapesGrouped's own just above -- but a genuinely
    // DIFFERENT soundness argument from either (positional splice-
    // congruence, not a byte-span multiset -- see that variant's own doc
    // comment for the full argument, and the module doc comment's "A LATER
    // round closes that other half anyway" paragraph for the short
    // version). For every ShapesUngrouped op among applied_ops whose
    // dissolved group resolves as one of p:spTree's own DIRECT BEFORE-tree
    // children (find_direct_group_child, restricted to top-level --
    // ungroup_shapes_and_reserialize's own v1 boundary, never nested) and
    // whose own non-wrapper child count matches child_ids.len(), this
    // splices that group's own BEFORE-tree children into its own slot among
    // p:spTree's BEFORE-tree children (splice_group_children_into_sp_tree)
    // and requires the resulting VIRTUAL list to match p:spTree's own REAL
    // AFTER-tree children exactly, position for position, in both length
    // AND tag (same_tag_sequence) -- a cheap, purely structural bail before
    // the per-pair structural diff below ever runs. Only when that holds
    // does this pair virtual[i] against real_after[i] directly BY POSITION
    // (no LCS/tag-matching needed at all -- emit_sp_tree_with_ungrouped_group's
    // own doc comment guarantees this exact order, verified rather than
    // trusted by the congruence check just performed) and run the ordinary
    // diff_element walk on each pair (empty suppress_children_of for this
    // one call -- a full structural descent is exactly what this precheck
    // wants), requiring every resulting Delta match
    // ungroup_child_delta_conforms's own narrow xfrm-only contract, branched
    // by the promoted child's own tag exactly the way
    // emit_group_child_with_rewritten_xfrm's own match is branched. Only if
    // EVERY pair's every delta conforms does this add p:spTree's own
    // BEFORE-tree node index to suppress_children_of (so the generic
    // diff_element walk below never descends into it at all -- the same
    // targeted bypass ShapesReordered/ShapesGrouped already use) AND stage
    // every individual per-child delta directly into `pre_explained` below,
    // merged into `explained` once built (this op's contract does not route
    // through contract_covers at all -- see that function's own
    // ShapesUngrouped arm). Any failure at any step -- the group does not
    // resolve, the count mismatches, the tag sequence does not match
    // position-for-position, or even ONE delta among all the per-pair diffs
    // fails to conform -- aborts the WHOLE op's own contribution: no
    // suppression, no pre-explained rows, so the ordinary,
    // still-align_children-limited walk covers it exactly as it would with
    // no ShapesUngrouped op present at all (the honest, unexplained-loss
    // answer for a genuine concurrent edit -- see
    // ungroup_with_corrupted_content_still_reports_loss in
    // crates/xenon-model/tests/loss.rs for the real, executed proof).
    let mut pre_explained: Vec<LossRow> = Vec::new();
    for op in applied_ops {
        if let EditOpKind::ShapesUngrouped {
            group_id,
            child_ids,
        } = op
        {
            let Some((b_sp_tree, _)) = find_by_tag_suffix(
                &before_tree,
                before_tree.root_index(),
                &root_path(&before_tree),
                b"spTree",
            ) else {
                continue;
            };
            let Some((a_sp_tree, a_sp_tree_path)) = find_by_tag_suffix(
                &after_tree,
                after_tree.root_index(),
                &root_path(&after_tree),
                b"spTree",
            ) else {
                continue;
            };
            let Some(b_group_node) =
                find_direct_group_child(&before_tree, b_sp_tree, touched_part, *group_id)
            else {
                continue;
            };
            let Some(virtual_before) = splice_group_children_into_sp_tree(
                &before_tree,
                b_sp_tree,
                b_group_node,
                child_ids.len(),
            ) else {
                continue;
            };
            let after_paths = child_paths(&after_tree, a_sp_tree, &a_sp_tree_path);
            let real_after: Vec<usize> = after_paths.iter().map(|(n, _)| *n).collect();
            if !same_tag_sequence(&before_tree, &virtual_before, &after_tree, &real_after) {
                continue;
            }

            let mut child_deltas: Vec<Delta> = Vec::new();
            let mut conforms = true;
            'pairs: for (i, (&b_node, &a_node)) in
                virtual_before.iter().zip(real_after.iter()).enumerate()
            {
                let Some(child_tag) = tag_name(&before_tree, b_node) else {
                    conforms = false;
                    break 'pairs;
                };
                let child_path = &after_paths[i].1;
                let mut pair_deltas: Vec<Delta> = Vec::new();
                diff_element(
                    &before_tree,
                    b_node,
                    &after_tree,
                    a_node,
                    child_path,
                    &[],
                    &mut pair_deltas,
                );
                for delta in &pair_deltas {
                    if !ungroup_child_delta_conforms(child_tag, child_path, delta) {
                        conforms = false;
                        break 'pairs;
                    }
                }
                child_deltas.extend(pair_deltas);
            }

            if conforms {
                suppress_children_of.push(b_sp_tree);
                for delta in child_deltas {
                    pre_explained.push(LossRow {
                        part: touched_part.to_string(),
                        path: delta.path,
                        kind: delta.kind,
                    });
                }
            }
        }
    }

    // EditOpKind::ShapeDuplicated's own precheck, same slot as the three
    // above -- a THIRD distinct soundness argument again (see that
    // variant's own doc comment for the full reasoning): neither a
    // byte-span MULTISET (ShapesReordered/ShapesGrouped -- the sibling
    // COUNT itself never changes for either of those) nor a positional-
    // splice congruence against a VIRTUAL reconstruction of a KNOWN group
    // (ShapesUngrouped). This is closer to yet simpler than either:
    // duplicate_shape_and_reserialize adds exactly ONE new sibling
    // somewhere in its container's own direct-children list, so removing
    // whichever AFTER-tree child resolves to `new_id` must reproduce the
    // BEFORE-tree's own full children list byte-for-byte, position for
    // position -- no "unwrap a group" bookkeeping needed, since nothing
    // else in the container ever moves. For every ShapeDuplicated op among
    // applied_ops whose `original_id`/`new_id` both resolve (p:sp/p:cxnSp
    // only -- find_shape_node/find_shape_container's own stated reach,
    // this variant's own doc comment states this round's scope boundary)
    // to the SAME container on both sides (by path, not merely by node
    // index -- the two trees never share indices) and whose own children
    // satisfy that removal property, this stages the container-level
    // ElementInserted row AND the clone's own single p:cNvPr@id delta
    // directly into `pre_explained`, then suppresses that container's
    // children the same way the three prechecks above do. Any failure at
    // any step contributes nothing, so the ordinary walk covers it exactly
    // as it would with no ShapeDuplicated op present at all (the honest,
    // unexplained-loss answer for a genuine concurrent edit).
    for op in applied_ops {
        if let EditOpKind::ShapeDuplicated {
            original_id,
            new_id,
        } = op
        {
            let Some((orig_node, _)) = find_shape_node(&before_tree, touched_part, *original_id)
            else {
                continue;
            };
            let Some((before_container, before_container_path)) =
                find_shape_container(&before_tree, touched_part, *original_id)
            else {
                continue;
            };
            let Some((new_node, new_path)) = find_shape_node(&after_tree, touched_part, *new_id)
            else {
                continue;
            };
            let Some((after_container, after_container_path)) =
                find_shape_container(&after_tree, touched_part, *new_id)
            else {
                continue;
            };
            if before_container_path != after_container_path {
                continue;
            }

            let before_children: Vec<usize> =
                element_children(&before_tree, before_container).to_vec();
            let after_children: Vec<usize> =
                element_children(&after_tree, after_container).to_vec();
            if after_children.len() != before_children.len() + 1 {
                continue;
            }
            let Some(new_pos) = after_children.iter().position(|&n| n == new_node) else {
                continue;
            };

            // Every OTHER direct child (element or not -- element_outer_
            // content's own doc comment, the identical "check every direct
            // child, not just elements" conservatism ShapesReordered's own
            // multiset check already established) must reproduce the
            // BEFORE-tree's own children list byte-for-byte, position for
            // position, once the clone itself is removed from the AFTER
            // list.
            let mut rest_matches = true;
            let mut b_iter = before_children.iter();
            for (i, &a_node) in after_children.iter().enumerate() {
                if i == new_pos {
                    continue;
                }
                let Some(&b_node) = b_iter.next() else {
                    rest_matches = false;
                    break;
                };
                if !eq_bytes(
                    element_outer_content(&before_tree, b_node),
                    element_outer_content(&after_tree, a_node),
                ) {
                    rest_matches = false;
                    break;
                }
            }
            if b_iter.next().is_some() {
                rest_matches = false;
            }
            if !rest_matches {
                continue;
            }

            // The clone's own content, paired DIRECTLY against the
            // original (no align_children guesswork -- the identical "pair
            // positionally, not by tag-only LCS" posture
            // EditOpKind::ShapesUngrouped's own per-pair walk already
            // establishes one container level up) must differ by EXACTLY
            // one delta: the minted p:cNvPr@id
            // (crate::emit::clone_shape_with_new_id's own doc comment --
            // "byte-for-byte identical to the original except its own
            // p:cNvPr@id").
            let mut clone_deltas: Vec<Delta> = Vec::new();
            diff_element(
                &before_tree,
                orig_node,
                &after_tree,
                new_node,
                &new_path,
                &[],
                &mut clone_deltas,
            );
            let conforms = clone_deltas.len() == 1
                && clone_deltas[0].path.ends_with("p:cNvPr#0")
                && matches!(
                    &clone_deltas[0].kind,
                    DeltaKind::AttributeChanged { attr, .. } if attr == "id"
                );
            if !conforms {
                continue;
            }
            let Some(tag) = tag_name(&after_tree, new_node) else {
                continue;
            };

            suppress_children_of.push(before_container);
            pre_explained.push(LossRow {
                part: touched_part.to_string(),
                path: before_container_path,
                kind: DeltaKind::ElementInserted {
                    tag: String::from_utf8_lossy(tag).into_owned(),
                },
            });
            for delta in clone_deltas {
                pre_explained.push(LossRow {
                    part: touched_part.to_string(),
                    path: delta.path,
                    kind: delta.kind,
                });
            }
        }
    }

    // EditOpKind::ParagraphInserted's own MIDDLE-splice-position precheck
    // -- closes the module doc comment's own "remains real, buildable
    // future work" gap for this variant, via
    // locate_spliced_child_by_position's own generalization of
    // EditOpKind::ShapeDuplicated's own precheck technique from IDENTITY
    // to POSITION (that function's own doc comment has the full argument).
    // The TRAILING case (at_index == the shape's own pre-call paragraph
    // count) already passes through this precheck too -- it is not a
    // separate code path, since the remainder-congruence check this leans
    // on holds at ANY splice position, trailing included; this precheck
    // simply SUBSUMES what the ordinary align_children-driven walk already
    // got right for that one position, rather than special-casing around
    // it. For every ParagraphInserted op among applied_ops whose `target`
    // (the single `target` parameter this whole call carries) is an
    // EditTarget::Shape resolving to a p:txBody on BOTH sides, whose own
    // children satisfy the removal property, AND whose fresh a:p's own
    // structural decomposition (emit_inserted_subtree) conforms EXACTLY to
    // this variant's own existing contract_covers arm (reused unchanged --
    // the SAME per-attribute validation the trailing-only case already
    // relied on, so a real edit whose fresh subtree carries anything
    // beyond synthesize_new_paragraph_xml's own fixed shape still falls
    // through to unexplained, never silently over-claimed), this stages
    // the fresh a:p's own rows directly into pre_explained and suppresses
    // p:txBody's own children the same way the four prechecks above do.
    // Any failure at any step -- wrong claimed at_index, a genuine
    // concurrent edit to a shifted same-tag sibling, an unrecognized fresh
    // shape -- contributes nothing, so the ordinary walk (and this
    // variant's own OLD trailing-only contract_covers arm) covers it
    // exactly as it would with no this precheck present at all --
    // `paragraph_inserted_in_the_middle_is_explained` and
    // `detects_an_unclaimed_shifted_sibling_edit_alongside_a_middle_paragraph_insert_as_unexplained`
    // (`crates/xenon-model/tests/loss.rs`) are the positive/negative proof
    // pair this is not over-forgiving.
    for op in applied_ops {
        if let EditOpKind::ParagraphInserted { at_index } = op {
            let Some(EditTarget::Shape { shape_id }) = target else {
                continue;
            };
            let Some((before_shape, before_shape_path)) =
                find_shape_node(&before_tree, touched_part, shape_id)
            else {
                continue;
            };
            let Some((after_shape, after_shape_path)) =
                find_shape_node(&after_tree, touched_part, shape_id)
            else {
                continue;
            };
            let Some((before_txbody, _)) =
                child_paths(&before_tree, before_shape, &before_shape_path)
                    .into_iter()
                    .find(|(c, _)| has_tag(&before_tree, *c, b"p:txBody"))
            else {
                continue;
            };
            let Some((after_txbody, after_txbody_path)) =
                child_paths(&after_tree, after_shape, &after_shape_path)
                    .into_iter()
                    .find(|(c, _)| has_tag(&after_tree, *c, b"p:txBody"))
            else {
                continue;
            };

            let Some((new_p, new_p_path)) = locate_spliced_child_by_position(
                &before_tree,
                before_txbody,
                &after_tree,
                after_txbody,
                &after_txbody_path,
                *at_index as usize,
                |t| t == b"a:p",
            ) else {
                continue;
            };

            let mut fresh_deltas: Vec<Delta> = Vec::new();
            emit_inserted_subtree(
                &after_tree,
                new_p,
                &after_txbody_path,
                &new_p_path,
                &mut fresh_deltas,
            );
            let conforms = fresh_deltas.iter().all(|d| {
                contract_covers(
                    EditOpKind::ParagraphInserted {
                        at_index: *at_index,
                    },
                    &before_shape_path,
                    d,
                )
            });
            if !conforms {
                continue;
            }

            suppress_children_of.push(before_txbody);
            for delta in fresh_deltas {
                pre_explained.push(LossRow {
                    part: touched_part.to_string(),
                    path: delta.path,
                    kind: delta.kind,
                });
            }
        }
    }

    // EditOpKind::RunInserted's own MIDDLE-splice-position precheck -- the
    // run-level counterpart of the ParagraphInserted precheck just above,
    // one tree level down (a target PARAGRAPH's own direct children,
    // rather than a target SHAPE's own p:txBody children). Reuses the
    // identical locate_spliced_child_by_position/contract_covers-validation
    // shape; `tag_matches` recognizes any of is_run_like_tag's three tags
    // (at_run_index's own combined a:r/a:br/a:fld index space) rather than
    // `a:p` alone. Inherits this variant's own EXISTING "every pre-existing
    // run-like child must be a:r-tagged" v1 scope boundary for free, with
    // no extra check needed: locate_spliced_child_by_position's own
    // `new_r_path` is computed from the REAL after-tree structure (the
    // fresh run's own TRUE tag-specific #k), so when an a:br/a:fld is
    // interspersed and that true #k diverges from the combined
    // `at_run_index`, the conforms check below (which still validates
    // against contract_covers's own `at_run_index`-assuming formula)
    // simply fails to match and this precheck falls through, the identical
    // safe-failure shape every case above already guarantees.
    for op in applied_ops {
        if let EditOpKind::RunInserted { at_run_index } = op {
            let Some(EditTarget::Paragraph {
                shape_id,
                paragraph_index,
            }) = target
            else {
                continue;
            };
            let Some((before_shape, before_shape_path)) =
                find_shape_node(&before_tree, touched_part, shape_id)
            else {
                continue;
            };
            let Some((after_shape, after_shape_path)) =
                find_shape_node(&after_tree, touched_part, shape_id)
            else {
                continue;
            };
            let Some((before_para, before_para_path)) = find_paragraph_in_shape(
                &before_tree,
                before_shape,
                &before_shape_path,
                paragraph_index,
            ) else {
                continue;
            };
            let Some((after_para, after_para_path)) = find_paragraph_in_shape(
                &after_tree,
                after_shape,
                &after_shape_path,
                paragraph_index,
            ) else {
                continue;
            };

            let Some((new_r, new_r_path)) = locate_spliced_child_by_position(
                &before_tree,
                before_para,
                &after_tree,
                after_para,
                &after_para_path,
                *at_run_index as usize,
                |t| matches!(t, b"a:r" | b"a:br" | b"a:fld"),
            ) else {
                continue;
            };

            let mut fresh_deltas: Vec<Delta> = Vec::new();
            emit_inserted_subtree(
                &after_tree,
                new_r,
                &after_para_path,
                &new_r_path,
                &mut fresh_deltas,
            );
            let conforms = fresh_deltas.iter().all(|d| {
                contract_covers(
                    EditOpKind::RunInserted {
                        at_run_index: *at_run_index,
                    },
                    &before_para_path,
                    d,
                )
            });
            if !conforms {
                continue;
            }

            suppress_children_of.push(before_para);
            for delta in fresh_deltas {
                pre_explained.push(LossRow {
                    part: touched_part.to_string(),
                    path: delta.path,
                    kind: delta.kind,
                });
            }
        }
    }

    // EditOpKind::RunSplit's own precheck. A split changes the NUMBER of
    // the paragraph's children, so -- like the splice above -- it cannot be
    // judged delta by delta; it is judged whole, here, and soundly:
    //   * the paragraph has exactly one more child than it had;
    //   * every child but the split run is byte-for-byte what it was, in
    //     the same order, around the two halves;
    //   * each half is an `a:r` whose attributes and whose every child
    //     except `a:t` are byte-for-byte the original's;
    //   * the halves' text, joined, is the original's text, with neither
    //     half empty.
    // Anything else falls through to the ordinary walk and is reported.
    for op in applied_ops {
        if let EditOpKind::RunSplit { run_index } = op {
            let Some(EditTarget::Paragraph {
                shape_id,
                paragraph_index,
            }) = target
            else {
                continue;
            };
            let Some((before_shape, before_shape_path)) =
                find_shape_node(&before_tree, touched_part, shape_id)
            else {
                continue;
            };
            let Some((after_shape, after_shape_path)) =
                find_shape_node(&after_tree, touched_part, shape_id)
            else {
                continue;
            };
            let Some((before_para, _)) = find_paragraph_in_shape(
                &before_tree,
                before_shape,
                &before_shape_path,
                paragraph_index,
            ) else {
                continue;
            };
            let Some((after_para, after_para_path)) = find_paragraph_in_shape(
                &after_tree,
                after_shape,
                &after_shape_path,
                paragraph_index,
            ) else {
                continue;
            };

            let before_children: Vec<usize> = element_children(&before_tree, before_para).to_vec();
            let a_pairs = child_paths(&after_tree, after_para, &after_para_path);
            if a_pairs.len() != before_children.len() + 1 {
                continue;
            }
            let run_like = |t: &[u8]| matches!(t, b"a:r" | b"a:br" | b"a:fld");
            let Some(pos) = before_children
                .iter()
                .enumerate()
                .filter(|(_, n)| tag_name(&before_tree, **n).is_some_and(run_like))
                .nth(*run_index as usize)
                .map(|(i, _)| i)
            else {
                continue;
            };
            let original = before_children[pos];
            let (left, left_path) = a_pairs[pos].clone();
            let (right, right_path) = a_pairs[pos + 1].clone();
            let untouched = before_children.iter().enumerate().all(|(i, &b_node)| {
                if i == pos {
                    return true;
                }
                let a_node = a_pairs[if i < pos { i } else { i + 1 }].0;
                eq_bytes(
                    element_outer_content(&before_tree, b_node),
                    element_outer_content(&after_tree, a_node),
                )
            });
            if !untouched
                || !run_is_half_of(&before_tree, original, &after_tree, left)
                || !run_is_half_of(&before_tree, original, &after_tree, right)
            {
                continue;
            }
            let text_of = |tree: &RawTree, run: usize| -> Vec<u8> {
                element_children(tree, run)
                    .iter()
                    .filter(|&&c| tag_name(tree, c) == Some(b"a:t".as_slice()))
                    .flat_map(|&c| element_inner_content(tree, c).to_vec())
                    .collect()
            };
            let (l_text, r_text) = (text_of(&after_tree, left), text_of(&after_tree, right));
            let mut joined = l_text.clone();
            joined.extend_from_slice(&r_text);
            if l_text.is_empty() || r_text.is_empty() || joined != text_of(&before_tree, original) {
                continue;
            }

            suppress_children_of.push(before_para);
            let mut fresh_deltas: Vec<Delta> = Vec::new();
            emit_inserted_subtree(
                &after_tree,
                right,
                &after_para_path,
                &right_path,
                &mut fresh_deltas,
            );
            for delta in fresh_deltas {
                pre_explained.push(LossRow {
                    part: touched_part.to_string(),
                    path: delta.path,
                    kind: delta.kind,
                });
            }
            pre_explained.push(LossRow {
                part: touched_part.to_string(),
                path: format!("{left_path}/a:t#0"),
                kind: DeltaKind::TextChanged {
                    before: String::from_utf8_lossy(&joined).into_owned(),
                    after: String::from_utf8_lossy(&l_text).into_owned(),
                },
            });
        }
    }

    let mut raw_deltas = Vec::new();
    let b_root = before_tree.root_index();
    let a_root = after_tree.root_index();
    let roots_match = match (
        tag_name(&before_tree, b_root),
        tag_name(&after_tree, a_root),
    ) {
        (Some(bn), Some(an)) => eq_bytes(bn, an),
        _ => false,
    };
    if roots_match {
        diff_element(
            &before_tree,
            b_root,
            &after_tree,
            a_root,
            &root_path(&before_tree),
            &suppress_children_of,
            &mut raw_deltas,
        );
    } else {
        raw_deltas.push(Delta {
            path: String::new(),
            kind: DeltaKind::NonElementNodeChanged,
        });
    }

    let target_path = match target {
        Some(t) => Some(resolve_target_path(&before_tree, touched_part, t).ok_or(
            LossDetectError::TargetNotFound {
                shape_id: t.shape_id(),
            },
        )?),
        None => None,
    };

    let mut explained = Vec::new();
    for delta in raw_deltas {
        let is_explained = match &target_path {
            Some(tp) => applied_ops
                .iter()
                .any(|op| contract_covers(op.clone(), tp, &delta)),
            None => false,
        };
        let row = LossRow {
            part: touched_part.to_string(),
            path: delta.path,
            kind: delta.kind,
        };
        if is_explained {
            explained.push(row);
        } else {
            unexplained.push(row);
        }
    }
    // EditOpKind::ShapesUngrouped's own precheck stages its own per-child
    // rows directly here, bypassing contract_covers entirely (that
    // variant's own doc comment) -- merged in only now, after the ordinary
    // walk above has already run, so a row this precheck pre-explains can
    // never accidentally shadow a genuine unexplained row the ordinary walk
    // would otherwise have produced for the very same delta (the two sets
    // are disjoint by construction: suppress_children_of already kept
    // p:spTree's own children out of raw_deltas whenever pre_explained is
    // non-empty for that container).
    explained.extend(pre_explained);

    Ok(LossSummary {
        explained,
        unexplained,
    })
}

/// IO-A4 steps 2-3/5 as narrowed for this engine's part-granularity writer
/// (see the module doc comment): part-set join (added/dropped, by raw ZIP
/// member name — App K B.20's own "member order... methods" facts feed
/// the same join), a member-order check over the common name sequence
/// (IO-INV-5), and byte-identity (method + CRC32 + raw compressed bytes)
/// for every common part OTHER than `touched_part`. Every row pushed here
/// is unconditionally unexplained — no [`EditOpKind`] in this module's
/// current op surface ever legitimately produces a package-structural or
/// foreign-part change.
fn check_other_parts(
    before_pptx_bytes: &[u8],
    before_inv: &PartInventory,
    after_pptx_bytes: &[u8],
    after_inv: &PartInventory,
    opc_limits: &OpcLimits,
    touched_part: &str,
    unexplained: &mut Vec<LossRow>,
) -> Result<(), LossDetectError> {
    for b in &before_inv.members {
        if !after_inv.members.iter().any(|a| a.name_raw == b.name_raw) {
            unexplained.push(LossRow {
                part: display_part_name(b),
                path: String::new(),
                kind: DeltaKind::PartDropped,
            });
        }
    }
    for a in &after_inv.members {
        if !before_inv.members.iter().any(|b| b.name_raw == a.name_raw) {
            unexplained.push(LossRow {
                part: display_part_name(a),
                path: String::new(),
                kind: DeltaKind::PartAdded,
            });
        }
    }

    let before_common: Vec<&Vec<u8>> = before_inv
        .members
        .iter()
        .map(|m| &m.name_raw)
        .filter(|n| after_inv.members.iter().any(|a| &a.name_raw == *n))
        .collect();
    let after_common: Vec<&Vec<u8>> = after_inv
        .members
        .iter()
        .map(|m| &m.name_raw)
        .filter(|n| before_inv.members.iter().any(|b| &b.name_raw == *n))
        .collect();
    if before_common != after_common {
        unexplained.push(LossRow {
            part: PACKAGE_LEVEL.to_string(),
            path: String::new(),
            kind: DeltaKind::MemberOrderChanged,
        });
    }

    for b in &before_inv.members {
        if b.part_name().as_deref() == Some(touched_part) {
            continue;
        }
        let Some(a) = after_inv.members.iter().find(|a| a.name_raw == b.name_raw) else {
            continue; // already reported PartDropped above
        };
        if b.method != a.method || b.crc32 != a.crc32 {
            unexplained.push(LossRow {
                part: display_part_name(b),
                path: String::new(),
                kind: DeltaKind::PartContentChanged,
            });
            continue;
        }
        let b_raw = read_member_raw_bytes(before_pptx_bytes, b, opc_limits).map_err(|error| {
            LossDetectError::Container {
                side: Side::Before,
                error,
            }
        })?;
        let a_raw = read_member_raw_bytes(after_pptx_bytes, a, opc_limits).map_err(|error| {
            LossDetectError::Container {
                side: Side::After,
                error,
            }
        })?;
        if b_raw.bytes != a_raw.bytes {
            unexplained.push(LossRow {
                part: display_part_name(b),
                path: String::new(),
                kind: DeltaKind::PartContentChanged,
            });
        }
    }
    Ok(())
}

/// Normalized part name when available, else a raw fallback (quarantined /
/// non-UTF8 members — [`MemberEntry::part_name`] returns `None` for
/// these, but this module must still be able to name them in a row).
fn display_part_name(m: &MemberEntry) -> String {
    m.part_name()
        .unwrap_or_else(|| format!("<raw:{}>", String::from_utf8_lossy(&m.name_raw)))
}
