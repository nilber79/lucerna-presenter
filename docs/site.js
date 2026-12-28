{
  // The room at the top of the page. The words are in the public domain.
  const slides = [
    { item: "Welcome", text: "Good morning\nWe're glad you're here", bg: "linear-gradient(160deg,#14406f,#071629)", glow: "#2f6aa8" },
    { item: "Come, Thou Fount", part: "Verse 1", text: "Come, thou Fount of every blessing,\nTune my heart to sing thy grace;", bg: "url(img/warm-lights.jpg)", glow: "#b46a2a" },
    { item: "Come, Thou Fount", part: "Verse 1", text: "Streams of mercy, never ceasing,\nCall for songs of loudest praise.", bg: "url(img/warm-lights.jpg)", glow: "#b46a2a" },
    { item: "Psalm 119:105", text: "Thy word is a lamp unto my feet,\nand a light unto my path.", bg: "url(img/embers.jpg)", glow: "#b0503a" },
    { item: "Blessed Assurance", part: "Chorus", text: "This is my story, this is my song,\nPraising my Savior all the day long;", bg: "url(img/blue-hour.jpg)", glow: "#2f8a93" },
    { item: "Announcements", text: "Community lunch\nSunday after the service", bg: "linear-gradient(160deg,#12686a,#07222b)", glow: "#2d8c86" },
  ];
  const $ = (id) => document.getElementById(id);
  const buttons = slides.map((slide, index) => {
    const button = document.createElement("button");
    button.type = "button";
    const screen = document.createElement("div");
    screen.className = "screen";
    screen.style.backgroundImage = slide.bg;
    screen.append(Object.assign(document.createElement("span"), { textContent: slide.text }));
    button.append(screen, Object.assign(document.createElement("small"), { textContent: slide.item }));
    button.addEventListener("click", () => show(index));
    $("slides").append(button);
    return button;
  });

  let live = 0;
  function show(index) {
    live = index;
    const slide = slides[index];
    const next = slides[index + 1];
    $("big").style.backgroundImage = slide.bg;
    $("big").parentElement.style.setProperty("--glow", slide.glow);
    $("big").firstElementChild.textContent = slide.text;
    $("item").textContent = slide.part ? `${slide.item}, ${slide.part}` : slide.item;
    $("now").textContent = slide.text;
    $("next").textContent = next ? next.text : "";
    $("phoneNow").textContent = slide.text;
    $("prev").disabled = index === 0;
    $("fwd").disabled = !next;
    buttons.forEach((button, i) => button.setAttribute("aria-pressed", i === index));
  }
  $("prev").addEventListener("click", () => show(Math.max(0, live - 1)));
  $("fwd").addEventListener("click", () => show(Math.min(slides.length - 1, live + 1)));
  show(1);

  const tick = () => ($("clock").textContent = new Date().toLocaleTimeString([], { hour: "numeric", minute: "2-digit" }));
  tick();
  setInterval(tick, 5000);

  // People in the seats: two rows of heads and shoulders.
  const person = (x, y, s, fill) =>
    `<path fill="${fill}" transform="translate(${x} ${y}) scale(${s})" d="M0-62c14 0 23 11 23 26 0 11-4 19-10 24 2 8 40 10 44 44v60h-114v-60c4-34 42-36 44-44-6-5-10-13-10-24 0-15 9-26 23-26z"/>`;
  let crowd = "";
  for (let i = 0; i < 12; i++) crowd += person(20 + i * 70, 88 + ((i * 7) % 5) * 3, 0.62, "#0b1c32");
  for (let i = 0; i < 9; i++) crowd += person(-8 + i * 102, 122 + ((i * 5) % 4) * 4, 0.86, "#040d19");
  document.querySelector(".crowd").innerHTML = crowd;

  // The demo video from YouTube, if the page names one.
  const film = document.querySelector(".film");
  if (film.dataset.youtube) {
    const frame = document.createElement("iframe");
    frame.src = `https://www.youtube-nocookie.com/embed/${encodeURIComponent(film.dataset.youtube)}`;
    frame.title = "Lucerna Presenter demo video";
    frame.allow = "fullscreen; picture-in-picture";
    frame.loading = "lazy";
    film.replaceChildren(frame);
  }

  // Point the links at the newest finished version, and the big buttons at
  // the file for the visitor's own system. Test versions such as
  // v0.2.0-test.1 are passed over. Without an answer from GitHub the links
  // keep leading to the Releases page.
  const systems = {
    "setup.exe": "Windows",
    ".dmg": "macOS on Apple processors",
    ".deb": "Ubuntu and Debian",
  };
  const platform = navigator.platform || "";
  const own = /^Mac/.test(platform) && navigator.maxTouchPoints < 2 ? ".dmg"
    : /^Linux/.test(platform) && !/Android/.test(navigator.userAgent) ? ".deb"
    : "setup.exe";
  fetch("https://api.github.com/repos/nilber79/lucerna-presenter/releases?per_page=100")
    .then((answer) => (answer.ok ? answer.json() : []))
    .then((releases) => {
      const finished = releases.filter((r) => !r.draft && /^v\d+\.\d+\.\d+$/.test(r.tag_name));
      // The build for one system can come out later than the others, so each
      // is looked up by itself.
      const newest = (ending) => {
        for (const release of finished) {
          const file = release.assets.find((a) => a.name.endsWith(ending));
          if (file) return { file, version: release.tag_name.slice(1) };
        }
      };
      document.querySelectorAll("[data-file]").forEach((a) => {
        const found = newest(a.dataset.file);
        if (found) a.href = found.file.browser_download_url;
      });
      const found = newest(own);
      if (!found) return;
      const note = `Version ${found.version} for ${systems[own]}, ${Math.round(found.file.size / 1e6)} MB.`;
      document.querySelectorAll("[data-download]").forEach((a) => (a.href = found.file.browser_download_url));
      document.querySelectorAll("[data-release]").forEach((p) => {
        const others = Object.assign(document.createElement("a"), { href: "#download", textContent: "Other systems" });
        p.replaceChildren(note, ...(p.closest("#download") ? [] : [" ", others]));
      });
    })
    .catch(() => {});
}
