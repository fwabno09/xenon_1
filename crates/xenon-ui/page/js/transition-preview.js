// --- Transitions: applied as chosen, and shown --------------------------------

/// Play the current slide's transition once, here, on the slide's own
/// picture -- the engine's bytes, moved and clipped by the browser, as the
/// slide show does. So a direction can be seen the moment it is chosen.
function previewTransition(t) {
  const img = $("slide");
  if (!t || t.effect === "none" || img.hidden) return;
  const ms = Math.max(350, TRANSITION_MS[t.speed] || TRANSITION_MS.fast);
  const dir = t.direction || "";
  const from = { left: "translate(100%, 0)", right: "translate(-100%, 0)", up: "translate(0, 100%)", down: "translate(0, -100%)" };
  const reveal = { left: "inset(0 0 0 100%)", right: "inset(0 100% 0 0)", up: "inset(100% 0 0 0)", down: "inset(0 0 100% 0)" };
  const whole = "0 0, 100% 0, 100% 100%, 0 100%, 0 0";
  let frames;
  switch (t.effect) {
    case "fade": frames = [{ opacity: 0 }, { opacity: 1 }]; break;
    case "cut": frames = [{ opacity: 0 }, { opacity: 0, offset: 0.7 }, { opacity: 1 }]; break;
    case "push": frames = [{ transform: from[dir] || from.left }, { transform: "translate(0, 0)" }]; break;
    case "wipe": frames = [{ clipPath: reveal[dir] || reveal.left }, { clipPath: "inset(0 0 0 0)" }]; break;
    case "split":
      if (dir.endsWith("_in")) {
        // Closing in from two edges: everything but a middle band, and the
        // band shrinks to nothing. An even-odd polygon is the page with a
        // hole in it; both ends have the same number of points.
        frames = dir.startsWith("vertical")
          ? [{ clipPath: `polygon(evenodd, ${whole}, 0 0, 0 100%, 100% 100%, 100% 0, 0 0)` },
             { clipPath: `polygon(evenodd, ${whole}, 50% 0, 50% 100%, 50% 100%, 50% 0, 50% 0)` }]
          : [{ clipPath: `polygon(evenodd, ${whole}, 0 0, 100% 0, 100% 100%, 0 100%, 0 0)` },
             { clipPath: `polygon(evenodd, ${whole}, 0 50%, 100% 50%, 100% 50%, 0 50%, 0 50%)` }];
      } else {
        frames = [{ clipPath: dir.startsWith("vertical") ? "inset(0 50% 0 50%)" : "inset(50% 0 50% 0)" },
                  { clipPath: "inset(0 0 0 0)" }];
      }
      break;
    default: return;
  }
  const wrap = $("canvasWrap");
  wrap.classList.add("previewing");
  const a = img.animate(frames, { duration: ms, easing: "ease-in-out" });
  a.finished.catch(() => {}).then(() => wrap.classList.remove("previewing"));
}

/// A transition control was changed: write it, then show it.
async function applyTransitionNow() {
  await applyTransition();
  previewTransition(slideFlags[current] && slideFlags[current].transition);
}

// ===========================================================================
// Insert: shapes and lines drawn by hand; tables, charts and diagrams built
// out of ordinary shapes.
//
// **What a table, a chart and a diagram are here.** Each is a set of
// rectangles, ellipses, lines and text boxes made with `add_shape` and
// dressed with the ordinary style ops -- so every cell can be typed in,
// every bar recoloured, every box moved, with the tools that already exist.
// They are NOT PowerPoint's own table, chart and SmartArt objects: this
// engine has no op that writes those yet, and the page says so wherever it
// offers them rather than letting the name imply it.
// ===========================================================================

