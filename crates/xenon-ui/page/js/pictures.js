// --- Pictures from this computer ----------------------------------------------
//
// Insert > Image, a picture file dropped anywhere on the editor, or the
// button in an empty picture box. The engine stores the image in the file
// and shows it in a new picture (`add_picture`, op set 0.26); the page's
// part is choosing the size and place -- or, for a picture box, fitting
// the picture to the box -- and handing over bytes the engine can draw.

/// The kinds of image the engine stores and draws: kept exactly as they
/// are. The page never redraws a picture itself (only the engine draws),
/// so any other kind is turned away with what to do instead.
const KEPT_IMAGE_TYPES = { "image/png": "png", "image/jpeg": "jpeg", "image/gif": "gif" };

/// How a sideways photo is put upright, by its EXIF orientation: the
/// frame's clockwise turn (degrees) and mirroring, which `a:xfrm` applies
/// mirror first. 5 to 8 swap the stored width and height.
const ORIENTED_FRAME = {
  2: { rot: 0, flipH: true }, 3: { rot: 180 }, 4: { rot: 0, flipV: true },
  5: { rot: 270, flipH: true }, 6: { rot: 90 }, 7: { rot: 90, flipH: true }, 8: { rot: 270 },
};

/// A JPEG's EXIF orientation and where its value sits: `{value, at}`
/// (value 1 = as stored). A phone photo is often stored sideways with a
/// tag saying which way up it goes. Some programs read the tag and some
/// do not, so the tag is set to 1 and the picture's frame does the
/// turning instead -- the same upright photo in every one of them.
function jpegOrientation(bytes) {
  const none = { value: 1, at: -1 };
  const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (v.byteLength < 4 || v.getUint16(0) !== 0xFFD8) return none;
  let at = 2;
  while (at + 4 <= v.byteLength) {
    const marker = v.getUint16(at);
    const size = v.getUint16(at + 2);
    if (marker === 0xFFE1 && at + 10 <= v.byteLength && v.getUint32(at + 4) === 0x45786966) {
      const tiff = at + 10;
      if (tiff + 8 > v.byteLength) return none;
      const little = v.getUint16(tiff) === 0x4949;
      const ifd = tiff + v.getUint32(tiff + 4, little);
      if (ifd + 2 > v.byteLength) return none;
      const count = v.getUint16(ifd, little);
      for (let i = 0; i < count; i++) {
        const entry = ifd + 2 + i * 12;
        if (entry + 10 > v.byteLength) return none;
        if (v.getUint16(entry, little) === 0x0112) {
          return { value: v.getUint16(entry + 8, little), at: entry + 8, little };
        }
      }
      return none;
    }
    if ((marker & 0xFF00) !== 0xFF00 || marker === 0xFFDA) return none;
    at += 2 + size;
  }
  return none;
}

function bytesToBase64(bytes) {
  let text = "";
  for (let i = 0; i < bytes.length; i += 0x8000) {
    text += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
  }
  return btoa(text);
}

/// Why a picture cannot go on a slide as it is, in words for the person
/// who chose it; null when it can.
function pictureRefusal(file) {
  if (!KEPT_IMAGE_TYPES[file.type]) {
    const kind = (file.type.split("/")[1] || "this kind of").toUpperCase().replace("SVG+XML", "SVG");
    return `Xenon can add PNG, JPEG and GIF pictures \u2014 ${kind} is not one yet. Save it as a PNG or JPEG first.`;
  }
  if (file.size > 30 * 1024 * 1024) return "That picture is over 30 MB \u2014 too big to put in a presentation";
  return null;
}

/// `file` as the engine will store it: `{format, base64, width, height,
/// turn}`, width and height the picture's pixels as it is seen (upright),
/// `turn` how its frame puts it upright when the photo was stored sideways.
async function pictureForSlide(file) {
  const bytes = new Uint8Array(await file.arrayBuffer());
  const url = URL.createObjectURL(file);
  try {
    const img = new Image();
    img.src = url;
    // The browser shows a photo upright, so these are the upright size.
    await img.decode();
    const format = KEPT_IMAGE_TYPES[file.type];
    let turn = null;
    if (format === "jpeg") {
      const tag = jpegOrientation(bytes);
      turn = ORIENTED_FRAME[tag.value] || null;
      if (turn) new DataView(bytes.buffer).setUint16(tag.at, 1, tag.little);
    }
    return {
      format, base64: bytesToBase64(bytes),
      width: img.naturalWidth || 1, height: img.naturalHeight || 1, turn,
    };
  } finally {
    URL.revokeObjectURL(url);
  }
}

/// Where a picture goes when it is put on the slide loose: at its own
/// size (96 pixels to the inch, as every slide program takes it), made
/// smaller to fit within most of the slide if it is bigger, centred -- or
/// centred on `at` (fractions of the slide) where it was dropped. The
/// upright picture's size `w`, `h` and middle `x`, `y`, in EMU.
function loosePlace(pic, at) {
  let w = pic.width * 9525;
  let h = pic.height * 9525;
  const k = Math.min(1, (slideCx * 0.8) / w, (slideCy * 0.8) / h);
  w = Math.max(1, Math.round(w * k));
  h = Math.max(1, Math.round(h * k));
  const midX = at ? at.x * slideCx : slideCx / 2;
  const midY = at ? at.y * slideCy : slideCy / 2;
  return {
    w, h, deg: 0, crop: null,
    // The middle, kept on the slide.
    x: Math.max(w / 2, Math.min(midX, slideCx - w / 2)),
    y: Math.max(h / 2, Math.min(midY, slideCy - h / 2)),
  };
}

/// Where a picture goes to FILL the empty picture box `b` (a `boxOf`):
/// the box itself, showing as much of the picture as fills it. What does
/// not fit is cut away, the same share from both sides or from top and
/// bottom -- a crop, so cropping the picture (double-click) has it back.
/// `crop` is that share of the picture as it is seen, in the 100000ths a
/// crop is counted in: `across` from each side, `down` from top and bottom.
function boxPlace(pic, b) {
  const w = b.ext.cx, h = b.ext.cy;
  const wide = (pic.width / pic.height) / (w / h);
  const cut = (share) => Math.max(0, Math.min(45000, Math.round(share * 50000)));
  const across = wide > 1 ? cut(1 - 1 / wide) : 0;
  const down = wide < 1 ? cut(1 - wide) : 0;
  const mid = centreOf(b);
  return { w, h, deg: b.deg, x: mid.x, y: mid.y, crop: across + down >= 50 ? { across, down } : null };
}

/// A crop of the picture as it is seen (`boxPlace`), as the shares of the
/// picture as it is STORED that a crop is given in: a photo stored on its
/// side has the upright one's sides at its top and bottom.
function storedCrop(crop, quarter) {
  if (!crop) return null;
  const [side, end] = quarter ? [crop.down, crop.across] : [crop.across, crop.down];
  return { l: side, r: side, t: end, b: end };
}

/// The id of what a transaction made, or nothing.
function createdBy(result) {
  return (result && (result.applied || []).map((done) => done.created).find(Boolean)) || null;
}

/// Put the picture `add` describes where the empty picture box `boxId`
/// is, cut to `crop` (the picture's own sides, or null), and take that
/// box away: one step to take back. The new picture's id, or null.
///
/// The picture is added BEFORE the box is deleted, so it is never given
/// the id the box had: the page tells shapes apart by their ids.
async function fillPictureBox(add, boxId, crop) {
  const ops = [add, { delete_shape: { target: boxId } }];
  if (!crop) return createdBy(await postEdit({ ops }, "add_picture"));
  return asOneStep(async () => {
    const created = createdBy(await sendTxn(ops, "add_picture"));
    if (!created) return null;
    const cut = { set_picture_crop: { target: created, ...crop } };
    if (!(await postEdit({ ops: [cut] }, "add_picture"))) await refreshAfterEdits();
    return created;
  });
}

/// The empty picture box the next chosen file is for, when the chooser was
/// opened from one.
let pictureBoxWaiting = null;

/// Ask for a picture to fill the empty picture box `id`.
function choosePictureFor(id) {
  pictureBoxWaiting = id;
  $("imgFile").value = "";
  $("imgFile").click();
}

/// Put the picture in `file` on the slide being shown: loose (`loosePlace`,
/// at `at` when it was dropped), or filling the empty picture box `into`
/// when it was chosen for one or dropped on one (`boxPlace`).
async function insertImageFile(file, at, into) {
  if (slideCount === 0) return;
  if (!file || !/^image\//.test(file.type)) {
    setStatus("That is not a picture");
    return;
  }
  const refused = pictureRefusal(file);
  if (refused) {
    setStatus(refused);
    return;
  }
  if (typing || cellTyping || typingStop) await stopTyping();
  if (cropping) await finishCrop(true);
  setStatus("Adding the picture\u2026");
  let pic;
  try {
    pic = await pictureForSlide(file);
  } catch (e) {
    setStatus("That picture could not be read");
    logEdit(`Picture added \u2014 not applied: ${file.name || "the file"} could not be read (${e})`, "bad");
    return;
  }
  // The box is looked for only now: the slide may have changed while the
  // file was chosen and read.
  const boxShape = into ? slideShapes.find((s) => s.id === into && promptKind(s) === "picture") : null;
  const box = boxShape ? boxOf(boxShape.id) : null;
  const place = box ? boxPlace(pic, box) : loosePlace(pic, at);
  // A quarter-turned frame holds the photo as it was stored: its own box
  // is the upright one turned, about the same middle -- and the sides of
  // the stored photo are the upright one's top and bottom.
  const turn = pic.turn || { rot: 0 };
  const quarter = turn.rot === 90 || turn.rot === 270;
  const [fw, fh] = quarter ? [place.h, place.w] : [place.w, place.h];
  const add = { add_picture: {
    slide: current,
    off_emu: { x: Math.round(place.x - fw / 2), y: Math.round(place.y - fh / 2) },
    ext_emu: { cx: fw, cy: fh },
    rot_60kdeg: Math.round(wholeTurn(place.deg + turn.rot) * 60000), flip_h: !!turn.flipH, flip_v: !!turn.flipV,
    format: pic.format, image_base64: pic.base64,
  } };
  const created = box
    ? await fillPictureBox(add, box.id, storedCrop(place.crop, quarter))
    : createdBy(await postEdit({ ops: [add] }, "add_picture"));
  if (!created) return;
  await selectShape(created);
  setStatus(box && place.crop
    ? "Picture added \u2014 double-click it to choose which part shows"
    : "Picture added \u2014 drag it to move it, double-click it to crop it");
}
