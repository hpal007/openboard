# Website

A landing page and a changelog, plain HTML, CSS, and JavaScript with no build step, showing the app's light
look: `index.html`, `styles.css`, `main.js` (reveal on scroll), and `theme.js`, a working copy of
the app's theme editor that recolors a small window.

The changelog (`changelog.html`, `changelog.css`, `changelog.js`) draws the GitHub releases' notes
from `shared/releases.js`. The Pages workflow rewrites that file on every deploy, so a release needs
no edit here; after editing a published release's notes, run the Site workflow again. To give a
release a headline, add it to `ABOUT` in `changelog.js`. Every release folds; the latest starts open.

## Shared

- `shared/facts.js`: the numbers and links every page shows (version, size, idle CPU and memory,
  download and repository links). Pages have the same text written in; the script fills elements
  marked `data-fact` and `data-fact-href`. The Pages workflow sets the version from the latest
  release.
- `shared/clips/`: the motion clips, light and dark, as MP4 with a still. `shared/clips.js` plays
  them (only on screen, never with reduced motion).
- `shared/shots/`: app screenshots from `mac/tools/snap.sh`, as JPEG at 2000 px wide.
- `shared/icons/`: the ten app icons as light and dark tiles, from `mac/tools/make_icon --tiles`.

## Preview

```bash
python3 -m http.server 4173 --directory site
```

Then open http://localhost:4173/.

Downloads point at `releases/latest/download/OpenBoard.dmg`, which the release workflow attaches
to every release, so the links never change.
