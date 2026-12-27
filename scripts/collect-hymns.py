"""Makes the hymns that come with Lucerna from a copy of the Open Hymnal
Project (https://github.com/mzealey/openhymnal), all in the public domain.

    python -I scripts/collect-hymns.py openhymnal/Complete crates/import/data/hymns.json
"""

import json
import pathlib
import re
import sys


def read(path):
    data = path.read_bytes()
    try:
        return data.decode("utf-8")
    except UnicodeDecodeError:
        return data.decode("latin-1")


def tidy(text):
    """Dashes as they are printed, and nothing of the music."""
    text = text.replace("\\-", "-").replace("_", "").replace("  ", " ")
    text = re.sub(r"([\w,])- ?(?=[A-Z])", "\\1 \u2013 ", text)
    text = re.sub(r",- (?=[a-z])", ", ", text)
    return re.sub(r"(\w)- (?=[a-z])", r"\1-", text)


def syllables(line):
    """The words under one line of notes, as (syllable, ends its word)."""
    out = []
    for token in re.sub(r"\\+-", "\x01", line.replace("|", " ")).split():
        for piece in re.findall(r"[^-]+-?|-", token):
            text = piece.rstrip("-")
            # A star or a line holds the syllable before.
            text = text.replace("*", "").replace("_", "").replace("\x01", "-")
            if not text:
                # "word- * next" goes on after the pause; "- " alone joins.
                if piece.endswith("-") and out:
                    out[-1] = (out[-1][0], False)
                continue
            out.append((text.replace("~", " "), not piece.endswith("-")))
    return out


def halves(line):
    """A long line in two, after punctuation near its middle if there is any."""
    if len(line) <= 56:
        return [line]
    spaces = [m.start() for m in re.finditer(" ", line)]
    far = lambda at: abs(at - len(line) / 2) + (0 if line[at - 1] in ",;:.!?" else len(line) / 5)
    at = min(spaces, key=far)
    return halves(line[:at]) + halves(line[at + 1 :])


def in_lines(sung, meter):
    """Syllables as text, in the lines the poem has."""
    words, word, count = [], "", 0
    for text, ends in sung:
        word += text
        count += 1
        if ends:
            words.append((word, count))
            word = ""
    if word:
        words.append((word, count))
    total = sum(meter)
    breaks = set()
    if total and count % total == 0:
        at = 0
        while at < count:
            for beat in meter:
                at += beat
                breaks.add(at)
    ends = {c for _, c in words}
    by_meter = breaks and breaks <= ends
    lines, line = [], []
    for n, (word, at) in enumerate(words):
        line.append(word)
        after = words[n + 1][0].lstrip("\"'(\u201c\u2018") if n + 1 < len(words) else ""
        if by_meter:
            new = at in breaks
        else:
            long = sum(len(w) + 1 for w in line)
            stop = word[-1] in ",;:.!?\"'\u201d\u2014-"
            new = after[:1].isupper() and stop and long > 14 and after.split("'")[0] != "I"
        if new or not after:
            lines.append(" ".join(line))
            line = []
    if line:
        lines.append(" ".join(line))
    lines = [short for line in lines for short in halves(line)]
    text = "\n".join(l[:1].upper() + l[1:] for l in lines)
    return tidy(text), bool(by_meter)


def hymn(text):
    get = lambda tag: [l[len(tag):].strip() for l in text.splitlines() if l.startswith(tag)]
    meter = get("%OHMETRICAL")
    meter = [int(n) for n in re.findall(r"\d+", meter[0])] if meter else []
    if not get("T:"):
        return None
    title = get("T:")[0]
    words = next((c[6:].strip() for c in get("C:") if c.startswith("Words:")), None)
    if words is None:
        both = next((c for c in get("C:") if c.lower().startswith("words and")), "")
        words = both.split(":", 1)[-1].strip()
    words = re.split(r"\s+Music\b", words)[0] or get("%OHAUTHOR")[0]
    words = re.sub(r"\s+", " ", words).rstrip(". ")
    # The project also takes newer words that may be "freely distributed".
    # Only old ones are in the public domain without a doubt.
    if any(int(year) >= 1930 for year in re.findall(r"\b(?:19|20)\d\d\b", words)):
        return None
    if "copyright" in words.lower() or not any("public domain" in c for c in get("C:")):
        return None
    # The lines of words under each line of notes.
    groups, group = [], []
    for line in text.splitlines():
        if line.startswith("w:"):
            group.append(syllables(line[2:]))
        elif group:
            groups.append(group)
            group = []
    if group:
        groups.append(group)
    groups = [[s for s in g] for g in groups]
    if not groups:
        return None
    count = max(len(g) for g in groups)
    verses, refrain = [[] for _ in range(count)], []
    for g in groups:
        if len(g) == 1 and count > 1:
            refrain += g[0]
        elif len(g) == count:
            for verse, sung in zip(verses, g):
                verse += sung
        else:
            return None
        if refrain and len(g) > 1:
            return None
    out, metered = [], 0
    for n, verse in enumerate(verses):
        number = n + 1
        if verse:
            first = re.match(r"\s*(\d+)", verse[0][0])
            number = int(first[1]) if first else number
            verse[0] = (re.sub(r"^\s*\d+[.,]?\s*", "", verse[0][0]), verse[0][1])
            verse = [s for s in verse if s[0]]
        words_, good = in_lines(verse, meter)
        metered += good
        # Two verses under the same notes, one after the other.
        for part in re.split(r"\n(?=\d+\. )", words_):
            own = re.match(r"(\d+)\. ", part)
            out.append((int(own[1]) if own else number, part[own.end() if own else 0 :]))
    out = [part for _, part in sorted(out, key=lambda p: p[0])]
    chorus = None
    if refrain:
        refrain[0] = (re.sub(r"^\s*(Refrain|Chorus)[:.]?\s*", "", refrain[0][0]), refrain[0][1])
        refrain = [s for s in refrain if s[0]]
        chorus, _ = in_lines(refrain, [])
    # Verses printed below the music.
    extra, part = [], []
    for line in get("W:") + [""]:
        line = re.sub(r"^\d+\.\s*", "", line.strip())
        if line:
            part.append(line)
        elif part:
            extra.append(tidy("\n".join(part)))
            part = []
    return dict(title=title, words=words, verses=out + extra, chorus=chorus), metered == len(verses)


def main():
    found, skipped, poem = {}, [], 0
    for path in sorted(pathlib.Path(sys.argv[1]).glob("*/*.abc")):
        got = hymn(read(path))
        if got is None:
            skipped.append(path.stem)
            continue
        one, metered = got
        key = re.sub(r"\W", "", one["title"].lower() + one["verses"][0].lower())[:60]
        poem += metered
        found.setdefault(key, {k: v for k, v in one.items() if v})
    hymns = sorted(found.values(), key=lambda h: h["title"])
    pathlib.Path(sys.argv[2]).write_text(
        json.dumps(hymns, ensure_ascii=False, indent=0) + "\n", encoding="utf-8"
    )
    print(len(hymns), "hymns,", poem, "in the lines of their meter, left out:", len(skipped), skipped[:40])


main()
