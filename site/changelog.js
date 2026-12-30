// Draws the changelog from shared/releases.js, the GitHub releases' own notes.

// A release's headline, by version; a release without one shows its number alone.
const ABOUT = {
  "0.3.0": { headline: "Attach files, and use it in your language." },
  "0.2.0": { headline: "Windows and Linux join the Mac." },
  "0.1.0": { headline: "The first release: a board for one person." },
};
// Sections for people who work on OpenBoard start folded.
const FOLDED = ["Build, tests, and CI", "Docs and website"];
// Sections that aren't changes.
const SKIPPED = ["Install"];
const SHOWN = 5;

const escape = (text) => text.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const inline = (text) => escape(text)
  .replace(/`([^`]+)`/g, "<code>$1</code>")
  .replace(/\*\*([^*]+)\*\*/g, "<b>$1</b>")
  .replace(/\[([^\]]+)\]\((https?:\/\/[^)\s]+)\)/g, '<a href="$2">$1</a>');

// The notes are `##` or `###` sections, `**Platform**` groups inside them, and `-` lists.
function parse(body) {
  const sections = [];
  let section, group, skipping = false, fenced = false;
  const open = (name) => {
    section = { name, groups: [] };
    sections.push(section);
    group = null;
  };
  const current = () => {
    if (!section) open("");
    if (!group) section.groups.push((group = { name: "", items: [], text: [] }));
    return group;
  };
  for (const raw of body.split("\n")) {
    const line = raw.trim();
    if (line.startsWith("```")) { fenced = !fenced; continue; }
    if (fenced || !line || line.startsWith("**Full Changelog**")) continue;
    let match;
    if ((match = line.match(/^#{2,3} (.+)/))) {
      skipping = SKIPPED.includes(match[1]);
      if (match[1].startsWith("What's changed")) section = group = null;
      else if (!skipping) open(match[1]);
    } else if (skipping) continue;
    else if ((match = line.match(/^\*\*([^*]+)\*\*$/))) {
      if (!section) open("");
      section.groups.push((group = { name: match[1], items: [], text: [] }));
    } else if ((match = line.match(/^- (.+)/))) current().items.push(match[1]);
    else current().text.push(line);
  }
  return sections.filter((s) => s.groups.length);
}

function renderGroup(group, folded) {
  const text = group.text.map((t) => `<p>${inline(t)}</p>`).join("");
  const items = group.items.map((t, i) => `<li${!folded && i >= SHOWN && group.items.length > SHOWN + 1 ? " data-more" : ""}>${inline(t)}</li>`).join("");
  const hidden = !folded && group.items.length > SHOWN + 1;
  return `<div class="log-group">
    ${group.name ? `<h4>${escape(group.name)}</h4>` : ""}${text}
    ${items ? `<ul>${items}</ul>` : ""}
    ${hidden ? `<button type="button" class="log-more" aria-expanded="false">Show all ${group.items.length}</button>` : ""}
  </div>`;
}

function renderSection({ name, groups }) {
  const count = groups.reduce((n, g) => n + g.items.length, 0);
  const folded = FOLDED.includes(name);
  const body = groups.map((g) => renderGroup(g, folded)).join("");
  const title = name ? `${escape(name)} <small>${count || ""}</small>` : "";
  if (folded) return `<details class="log-section"><summary><h3>${title}</h3></summary>${body}</details>`;
  return `<section class="log-section">${title ? `<h3>${title}</h3>` : ""}${body}</section>`;
}

// Every release folds to its headline; only the latest starts open.
function renderRelease({ version, date, url, body }, index) {
  const about = ABOUT[version] ?? {};
  const id = `v${escape(version)}`;
  const day = new Date(date).toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric" });
  return `<article class="release${index ? " is-folded" : ""}" id="${id}">
    <header>
      <a class="release-version" href="#${id}">${escape(version)}</a>
      <time datetime="${escape(date)}">${day}</time>
      <a class="release-full" href="${escape(url)}">Full notes on GitHub</a>
    </header>
    <div class="release-notes">
      <h2><button type="button" class="release-toggle" aria-expanded="${!index}" aria-controls="${id}-notes">${escape(about.headline ?? `Version ${version}`)}</button></h2>
      <div id="${id}-notes" class="release-body">${parse(body).map(renderSection).join("")}</div>
    </div>
  </article>`;
}

const log = document.getElementById("log");
const [latest, ...earlier] = (window.RELEASES ?? []).map(renderRelease);
log.innerHTML = latest
  ? latest + (earlier.length ? `<h2 class="log-earlier">Earlier releases</h2>${earlier.join("")}` : "")
  : `<p class="log-empty">Read the notes on <a href="${window.FACTS.releases}">GitHub Releases</a>.</p>`;

function fold(release, folded) {
  release.classList.toggle("is-folded", folded);
  release.querySelector(".release-toggle").setAttribute("aria-expanded", !folded);
}

log.addEventListener("click", (event) => {
  const release = event.target.closest(".release");
  if (event.target.closest(".release-toggle")) fold(release, !release.classList.contains("is-folded"));
  if (event.target.closest(".release-version")) fold(release, false);
  const button = event.target.closest(".log-more");
  if (!button) return;
  const all = button.getAttribute("aria-expanded") !== "true";
  button.setAttribute("aria-expanded", all);
  button.parentElement.classList.toggle("is-all", all);
  button.textContent = all ? "Show less" : `Show all ${button.parentElement.querySelectorAll("li").length}`;
});

// A link to a release arrives before the release is drawn; a folded one opens.
const linked = location.hash && document.getElementById(location.hash.slice(1));
if (linked) {
  fold(linked, false);
  linked.scrollIntoView({ behavior: "instant" });
}
