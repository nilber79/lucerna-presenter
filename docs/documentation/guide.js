(() => {
  const panel = document.querySelector(".pages");
  if (matchMedia("(max-width:860px)").matches) panel.open = false;

  // What is on this page, at the right (above the text on a small screen).
  const toc = document.querySelector(".toc");
  const parts = [...document.querySelectorAll(".text h2[id], .text h3[id]")];
  if (parts.length > 1) {
    if (matchMedia("(max-width:1240px)").matches) toc.open = false;
    const list = document.createElement("ul");
    const links = new Map();
    for (const part of parts) {
      const link = Object.assign(document.createElement("a"), { href: `#${part.id}`, textContent: part.textContent });
      if (part.tagName === "H3") link.className = "deep";
      links.set(part, link);
      list.appendChild(document.createElement("li")).append(link);
    }
    toc.append(list);
    toc.hidden = false;
    const mark = () => {
      const now = parts.findLast((p) => p.getBoundingClientRect().top < 120);
      for (const [part, link] of links) {
        if (link.classList.toggle("now", part === now) && toc.scrollHeight > toc.clientHeight)
          toc.scrollTop = link.offsetTop - toc.clientHeight / 2;
      }
    };
    addEventListener("scroll", mark, { passive: true });
    mark();
  }

  // The page that is open can be far down in the menu.
  const here = document.querySelector("#pages [aria-current]");
  if (here && here.offsetTop > panel.clientHeight - 60) panel.scrollTop = here.offsetTop - panel.clientHeight / 2;

  // A button that copies each example.
  for (const pre of document.querySelectorAll(".text pre")) {
    const box = document.createElement("div");
    box.className = "mark";
    pre.before(box);
    const button = Object.assign(document.createElement("button"), { type: "button", textContent: "Copy" });
    box.append(pre, button);
    button.addEventListener("click", async () => {
      await navigator.clipboard.writeText(pre.textContent.trimEnd());
      button.textContent = "Copied";
      setTimeout(() => (button.textContent = "Copy"), 1500);
    });
  }

  // Search. The index is only fetched when someone types.
  const form = panel.querySelector("form");
  const box = form.querySelector("input");
  const found = document.getElementById("found");
  const pages = document.getElementById("pages");
  let index;
  form.hidden = false;
  form.addEventListener("submit", (e) => {
    e.preventDefault();
    found.querySelector("a")?.click();
  });

  // One entry for each section of each page.
  async function load() {
    const all = await (await fetch("search.json")).json();
    return all.flatMap(({ url, title, html }) => {
      const body = new DOMParser().parseFromString(html, "text/html").body;
      const sections = [{ url, title, part: "", text: "" }];
      for (const node of body.children) {
        if (/^H[23]$/.test(node.tagName)) sections.push({ url: `${url}#${node.id}`, title, part: node.textContent, text: "" });
        else sections.at(-1).text += ` ${node.textContent}`;
      }
      return sections;
    });
  }

  box.addEventListener("input", async () => {
    const words = box.value.toLowerCase().split(/\s+/).filter(Boolean);
    found.hidden = !words.length;
    pages.hidden = !!words.length;
    if (!words.length) return;
    try {
      index ??= load();
      const sections = await index;
      if (box.value.toLowerCase().split(/\s+/).filter(Boolean).join() !== words.join()) return;
      const score = (s) => {
        const [title, part, text] = [s.title, s.part, s.text].map((t) => t.toLowerCase());
        let sum = 0;
        for (const w of words) {
          const n = (part.includes(w) ? 6 : 0) + (title.includes(w) ? 4 : 0) + (text.includes(w) ? 1 : 0);
          if (!n) return 0;
          sum += n;
        }
        return sum;
      };
      const hits = sections.map((s) => [score(s), s]).filter(([n]) => n).sort((a, b) => b[0] - a[0]).slice(0, 12);
      found.replaceChildren();
      if (!hits.length) found.append(Object.assign(document.createElement("p"), { textContent: "Nothing found. Try another word." }));
      for (const [, s] of hits) {
        const link = Object.assign(document.createElement("a"), { href: s.url, textContent: s.part || s.title });
        if (s.part) link.append(Object.assign(document.createElement("small"), { textContent: s.title }));
        found.append(link);
      }
    } catch {
      index = undefined;
      found.textContent = "The search didn't load. Try again.";
    }
  });
})();
