// Aurora, the theme whose colours follow the time of day: night violet at
// midnight, morning rose at 6, sea teal at noon, dusk amber at 18, and
// between them the hues turn the short way round the colour wheel. Pure
// functions of the hour, so the contrast test can sample the whole day.
//
// Contract: auroraTokens(hour) for any hour in [0, 24] returns every colour
// token App.css defines, as CSS values. Over a black and over a white desktop
// the inks hold the app's contrast standard at every hour (text, dim, accent,
// error, added 4.5:1; faint 3:1; on-accent on accent 4.5:1).

/** [hour, hue of the panel, hue of the accent] */
const STOPS: readonly (readonly [number, number, number])[] = [
  [0, 262, 280],
  [6, 340, 350],
  [12, 190, 175],
  [18, 28, 38],
  [24, 262, 280],
];

const PANEL_ALPHA = 0.92;
const FALLBACK_ALPHA = 0.99;

/** turn from hue a towards hue b the short way, t in [0, 1] */
function lerpHue(a: number, b: number, t: number): number {
  const d = ((b - a + 540) % 360) - 180;
  return (a + d * t + 360) % 360;
}

function hues(hour: number): [number, number] {
  for (let i = 0; i < STOPS.length - 1; i++) {
    const [h0, b0, a0] = STOPS[i];
    const [h1, b1, a1] = STOPS[i + 1];
    if (hour >= h0 && hour <= h1) {
      const t = (hour - h0) / (h1 - h0);
      return [lerpHue(b0, b1, t), lerpHue(a0, a1, t)];
    }
  }
  return [STOPS[0][1], STOPS[0][2]];
}

/** hsl (h in degrees, s and l in percent) to [r, g, b] in 0..255 */
function hslRgb(h: number, s: number, l: number): [number, number, number] {
  const sat = s / 100;
  const lig = l / 100;
  const k = (n: number) => (n + h / 30) % 12;
  const a = sat * Math.min(lig, 1 - lig);
  const f = (n: number) => lig - a * Math.max(-1, Math.min(k(n) - 3, Math.min(9 - k(n), 1)));
  return [f(0), f(8), f(4)].map((x) => Math.round(x * 255)) as [number, number, number];
}

const hex = (c: [number, number, number]) => "#" + c.map((x) => x.toString(16).padStart(2, "0")).join("");
const rgba = (c: [number, number, number], a: number) => `rgba(${c.join(", ")}, ${a})`;

/** Every colour token of App.css for the given hour (0..24, fractions allowed). */
export function auroraTokens(hour: number): Record<string, string> {
  const [hb, ha] = hues(hour);
  const bg = hslRgb(hb, 38, 9);
  const text = hslRgb(hb, 30, 94);
  const accent = hslRgb(ha, 90, 77);
  return {
    "--bg": rgba(bg, PANEL_ALPHA),
    "--bg-fallback": rgba(bg, FALLBACK_ALPHA),
    "--border": rgba(text, 0.09),
    "--border-strong": rgba(text, 0.18),
    "--text": hex(text),
    "--text-dim": hex(hslRgb(hb, 16, 74)),
    "--text-faint": hex(hslRgb(hb, 12, 56)),
    "--row-hover": rgba(text, 0.07),
    "--field-bg": rgba(text, 0.05),
    "--accent": hex(accent),
    "--accent-soft": rgba(accent, 0.09),
    "--accent-border": rgba(accent, 0.3),
    "--on-accent": hex(hslRgb(ha, 60, 8)),
    "--error": hex(hslRgb(2, 90, 74)),
    "--added": hex(hslRgb(140, 60, 66)),
    "--accent2": hex(hslRgb((ha + 60) % 360, 90, 68)),
  };
}

/** The local time as an hour of the day, e.g. 13.5 at half past one. */
export function hourOfDay(d: Date): number {
  return d.getHours() + d.getMinutes() / 60;
}
