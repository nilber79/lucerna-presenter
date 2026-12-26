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

  // Point the buttons at the newest finished Windows version: its installer,
  // or its zip for versions without one. Test versions such as v0.2.0-test.1
  // are passed over. Without an answer from GitHub the buttons keep leading
  // to the Releases page.
  fetch("https://api.github.com/repos/nilber79/lucerna-presenter/releases?per_page=100")
    .then((answer) => (answer.ok ? answer.json() : []))
    .then((releases) => {
      const finished = releases.filter((r) => !r.draft && /^v\d+\.\d+\.\d+$/.test(r.tag_name));
      document.querySelectorAll("[data-other]").forEach((a) => {
        const file = finished.flatMap((r) => r.assets).find((f) => f.name.endsWith(a.dataset.other));
        if (file) a.href = file.browser_download_url;
      });
      for (const release of finished) {
        const setup = release.assets.find((a) => /setup\.exe$/i.test(a.name));
        const file = setup || release.assets.find((a) => /windows.*\.zip$/i.test(a.name));
        if (!file) continue;
        const note = `Version ${release.tag_name.replace(/^v/, "")} for Windows, ${Math.round(file.size / 1e6)} MB ${setup ? "installer" : "zip"}.`;
        document.querySelectorAll("[data-steps]").forEach((list) => (list.hidden = (list.dataset.steps === "setup") !== !!setup));
        document.querySelectorAll("[data-download]").forEach((a) => (a.href = file.browser_download_url));
        document.querySelectorAll("[data-release]").forEach((p) => (p.textContent = note));
        return;
      }
    })
    .catch(() => {});
}
