(() => {
  const panel = document.querySelector(".pages");
  if (matchMedia("(max-width:860px)").matches) panel.open = false;

  // The sections of this page, under its name in the list.
  const here = document.querySelector("#pages [aria-current]");
  const parts = document.querySelectorAll("main h2[id]");
  if (here && parts.length > 1) {
    const list = document.createElement("ul");
    for (const part of parts) {
      const link = Object.assign(document.createElement("a"), { href: `#${part.id}`, textContent: part.textContent });
      list.appendChild(document.createElement("li")).append(link);
    }
    here.after(list);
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
        if (node.tagName === "H2") sections.push({ url: `${url}#${node.id}`, title, part: node.textContent, text: "" });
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
