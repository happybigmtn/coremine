"""Draws the docs' diagrams from the devnet r3 numbers: python3 docs/diagrams/make-diagrams.py.
Each SVG carries its own light panel, so it reads the same in the site's light and dark themes."""
from pathlib import Path

HERE = Path(__file__).parent
FONT = 'font-family="Schibsted Grotesk, Helvetica, Arial, sans-serif"'
INK, MUTED, RULE, PANEL, BRASS, MALACHITE = "#1B2430", "#4A5868", "#C9D1DA", "#F4F6F8", "#B88A2E", "#1F7A5C"
BUDGET, ERA, UNIT = 10**9, 3500, 10**6     # devnet r3: base units per epoch in era 0, epochs per era, 6 decimals


def supply_split():
    team = sum((BUDGET >> era) * ERA for era in range(76)) / UNIT        # coins; equals the mined lifetime
    mined, total = [], 0.0
    for era in range(10):
        total += (BUDGET >> era) * ERA / UNIT
        mined.append(total)
    width, height, left, base, top = 720, 420, 70, 330, 70
    scale = (base - top) / (2 * team)                                    # pixels per coin
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" role="img" aria-labelledby="t d">',
           '<title id="t">Coins in existence, era by era (devnet r3 test profile, 50/50, not the final allocation)</title>',
           '<desc id="d">The team allocation of 6,999,999.95 coins exists from creation. Mining adds 3,500,000 coins in '
           'era 0, then half as many each era, approaching another 6,999,999.95. The team share falls from 100% to '
           '66.7% after era 0 and approaches 50%.</desc>',
           f'<rect width="{width}" height="{height}" rx="14" fill="{PANEL}"/>',
           f'<text x="{left}" y="34" {FONT} font-size="15" font-weight="600" fill="{INK}">Devnet r3 test profile (50/50, not final): coins after each era (millions)</text>']
    for value in (0, 3.5, 7, 10.5, 14):
        y = base - value * UNIT * scale
        out.append(f'<line x1="{left}" x2="{width - 30}" y1="{y:.1f}" y2="{y:.1f}" stroke="{RULE}" stroke-width="1"/>')
        out.append(f'<text x="{left - 10}" y="{y + 4:.1f}" {FONT} font-size="12" fill="{MUTED}" text-anchor="end">{value:g}</text>')
    bar = 44
    gap = (width - 30 - left - 10 * bar) / 10
    for era, so_far in enumerate(mined):
        x = left + gap / 2 + era * (bar + gap)
        team_h, mined_h = team * scale, so_far * scale
        out.append(f'<rect x="{x:.1f}" y="{base - team_h:.1f}" width="{bar}" height="{team_h:.1f}" fill="{BRASS}"/>')
        out.append(f'<rect x="{x:.1f}" y="{base - team_h - mined_h:.1f}" width="{bar}" height="{mined_h:.1f}" fill="{MALACHITE}"/>')
        share = 100 * team / (team + so_far)
        out.append(f'<text x="{x + bar / 2:.1f}" y="{base - team_h - mined_h - 6:.1f}" {FONT} font-size="11" fill="{INK}" text-anchor="middle">{share:.1f}%</text>')
        out.append(f'<text x="{x + bar / 2:.1f}" y="{base + 18}" {FONT} font-size="12" fill="{MUTED}" text-anchor="middle">{era}</text>')
    out.append(f'<text x="{(left + width - 30) / 2:.1f}" y="{base + 38}" {FONT} font-size="12" fill="{MUTED}" text-anchor="middle">era (3,500 epochs each, at least about 36 days); the label is the team share</text>')
    out.append(f'<rect x="160" y="{base + 56}" width="12" height="12" fill="{BRASS}"/><text x="178" y="{base + 67}" {FONT} font-size="12" fill="{INK}">team allocation, minted at creation</text>')
    out.append(f'<rect x="420" y="{base + 56}" width="12" height="12" fill="{MALACHITE}"/><text x="438" y="{base + 67}" {FONT} font-size="12" fill="{INK}">mined so far</text>')
    out.append('</svg>')
    (HERE / "supply-split.svg").write_text("\n".join(out) + "\n")


def epoch_timeline():
    width, height, start, end, y = 760, 300, 40, 720, 150
    work, proof = 900, 1800
    at = lambda seconds: start + (end - start) * seconds / (work + proof)
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" role="img" aria-labelledby="t d">',
           '<title id="t">One epoch, start to collection</title>',
           '<desc id="d">An epoch starts and its seed is fixed from a recent slot hash. During the 900-second work window '
           'each miner squares 20,000,000 times and commits to the result. During the 1,800-second proof window each '
           'miner uploads a proof that the chain checks in 89 steps, and admits a claim. After the proof deadline every '
           'admitted claim collects an equal share of the budget.</desc>',
           f'<rect width="{width}" height="{height}" rx="14" fill="{PANEL}"/>',
           f'<text x="32" y="34" {FONT} font-size="15" font-weight="600" fill="{INK}">One epoch on devnet, to scale</text>',
           f'<rect x="{at(0):.1f}" y="{y - 22}" width="{at(work) - at(0):.1f}" height="44" fill="{MALACHITE}" rx="4"/>',
           f'<rect x="{at(work):.1f}" y="{y - 22}" width="{at(work + proof) - at(work):.1f}" height="44" fill="{BRASS}" rx="4"/>',
           f'<text x="{(at(0) + at(work)) / 2:.1f}" y="{y + 5}" {FONT} font-size="13" fill="#FFFFFF" text-anchor="middle" font-weight="600">work window, 900 s</text>',
           f'<text x="{(at(work) + at(work + proof)) / 2:.1f}" y="{y + 5}" {FONT} font-size="13" fill="{INK}" text-anchor="middle" font-weight="600">proof window, 1,800 s</text>']
    for seconds, name, note, anchor in ((0, "start", "seed fixed from a slot hash", "start"),
                                        (work, "commit deadline", "commitments close", "middle"),
                                        (work + proof, "proof deadline", "claims collect", "end")):
        x = at(seconds)
        out.append(f'<line x1="{x:.1f}" x2="{x:.1f}" y1="{y - 40}" y2="{y + 40}" stroke="{INK}" stroke-width="1.5"/>')
        out.append(f'<text x="{x:.1f}" y="{y - 50}" {FONT} font-size="12" font-weight="600" fill="{INK}" text-anchor="{anchor}">{name}</text>')
        out.append(f'<text x="{x:.1f}" y="{y + 58}" {FONT} font-size="12" fill="{MUTED}" text-anchor="{anchor}">{note}</text>')
    for index, (x, text) in enumerate(((at(0) + 8, "1. square 20,000,000 times"), (at(0) + 8, "2. commit before the deadline"),
                                       (at(work) + 8, "3. upload the proof, 89 checked steps"), (at(work) + 8, "4. admit the claim"))):
        out.append(f'<text x="{x:.1f}" y="{y + 90 + (index % 2) * 20}" {FONT} font-size="12" fill="{INK}">{text}</text>')
    out.append(f'<text x="{at(work + proof):.1f}" y="{y + 90}" {FONT} font-size="12" fill="{INK}" text-anchor="end">5. collect budget ÷ claims</text>')
    out.append('</svg>')
    (HERE / "epoch-timeline.svg").write_text("\n".join(out) + "\n")


if __name__ == "__main__":
    supply_split()
    epoch_timeline()
