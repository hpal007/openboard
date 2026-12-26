// The hero window rises into place as the page starts to scroll.
const shot = document.querySelector(".hero-shot");
const lift = () => shot?.style.setProperty("--lift", `${Math.max(0, 40 - scrollY / 6)}px`);
addEventListener("scroll", lift, { passive: true });
requestAnimationFrame(() => shot?.style.setProperty("--lift", "18px"));

// Rows, cards and lists come in as you reach them.
const targets = document.querySelectorAll(".row-media, .row-copy, .card, .themes-copy, .themes-stage, .rest-grid > div, .bench-grid > div, .dev-in, .faq-list dt, .steps li, .checks li, .facts > div");
targets.forEach((el, i) => {
  el.classList.add("rv");
  el.style.transitionDelay = `${(i % 4) * 60}ms`;
});
const seen = new IntersectionObserver((entries) => {
  for (const e of entries) if (e.isIntersecting) { e.target.classList.add("is-in"); seen.unobserve(e.target); }
}, { threshold: 0.12 });
targets.forEach((el) => seen.observe(el));

// The hero's download button offers the visitor's own platform; the download section lists all three.
const hero = document.getElementById("hero-download");
const ua = navigator.userAgent;
const own = /Windows/.test(ua) ? ["windows", "i-windows", "Download for Windows"]
  : /Linux/.test(ua) && !/Android/.test(ua) ? ["linux", "i-linux", "Download for Linux"] : null;
if (hero && own) {
  const [fact, icon, label] = own;
  hero.dataset.factHref = fact;
  hero.href = window.FACTS?.[fact] ?? hero.href;
  hero.innerHTML = `<svg class="ico"><use href="#${icon}"/></svg>${label}`;
}

// The header's star count, from GitHub's public API, kept for an hour so a visit makes at most one call.
(async () => {
  const out = document.getElementById("star-count");
  if (!out) return;
  const key = "openboard-stars";
  let stars;
  try {
    const saved = JSON.parse(localStorage.getItem(key) || "null");
    if (saved && Date.now() - saved.at < 3600e3) stars = saved.stars;
  } catch {}
  if (stars === undefined) {
    try {
      const res = await fetch("https://api.github.com/repos/igorsyrbu/openboard", { headers: { Accept: "application/vnd.github+json" } });
      if (!res.ok) return;
      stars = (await res.json()).stargazers_count;
      localStorage.setItem(key, JSON.stringify({ stars, at: Date.now() }));
    } catch { return; }
  }
  if (typeof stars !== "number") return;
  out.textContent = stars >= 1000 ? `${(stars / 1000).toFixed(stars >= 10000 ? 0 : 1).replace(/\.0$/, "")}k` : String(stars);
  out.closest(".stars-count").hidden = false;
})();
