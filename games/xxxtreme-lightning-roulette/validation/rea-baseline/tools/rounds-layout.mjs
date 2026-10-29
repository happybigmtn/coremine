// Canvas targets in CSS px (copied from rounds.mjs LAYOUT, CM-36 measurements, verified on this game's stills).
export const LAYOUT = {
  desktop: { chip: [537, 760], bets: [['red', 670, 670], ['17', 707, 441]], spin: [1240, 760], idle: [700, 120], touch: false, sc: { w: 1440, h: 900 } },
  // portrait: game-frame coordinates; two variants because the wrapper's CLOSE GAME bar (45 px) comes and goes
  portrait: { chip: [50, 248], bets: [['red', 123, 338], ['17', 286, 362]], spin: [50, 683], idle: [300, 15], touch: true, sc: { w: 780, h: 1688 }, frame: true },
  'portrait-nobar': { chip: [50, 266], bets: [['red', 123, 358], ['17', 286, 382]], spin: [50, 722], idle: [300, 15], touch: true, sc: { w: 780, h: 1688 }, frame: true },
  landscape: { chip: [341, 262], bets: [['red', 397, 202], ['17', 420, 94]], spin: [679, 262], idle: [600, 10], touch: true, sc: { w: 1688, h: 780 }, frame: true },
  'landscape-nobar': { chip: [329, 297], bets: [['red', 397, 229], ['17', 418, 106]], spin: [711, 297], idle: [600, 10], touch: true, sc: { w: 1688, h: 780 }, frame: true },
  small: { chip: [383, 612], bets: [['red', 476, 547], ['17', 503, 384]], spin: [882, 612], idle: [500, 160], touch: false, sc: { w: 1024, h: 768 } },
  desktopx: { chip: [540, 738], bets: [['red', 670, 646], ['17', 707, 418]], spin: [1240, 740], idle: [700, 120], touch: false, sc: { w: 1440, h: 900 } },
};
