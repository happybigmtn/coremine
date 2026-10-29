use ratatui::{buffer::Buffer, layout::Rect, style::Color};

/// Caller-selected material colors; this raster has no public identity or clock.
#[derive(Clone, Copy, Debug)]
pub struct CurveColors {
    pub light: Color,
    pub body: Color,
    pub depth: Color,
}

/// Geometry in half-cell pixels: x advances one column, y advances half a row.
#[derive(Clone, Copy, Debug)]
pub struct FilledEllipse {
    pub center: (f64, f64),
    pub radii: (f64, f64),
    pub colors: CurveColors,
}

/// Equal colored wedges in an elliptical annulus, measured in half-cell pixels.
#[derive(Clone, Copy, Debug)]
pub struct AnnularSectors {
    pub center: (f64, f64),
    pub radii: (f64, f64),
    /// Fraction of each outer radius left uncovered; zero fills the center.
    pub inner_ratio: f64,
    /// Clockwise radians from twelve o'clock to the first sector's leading boundary.
    pub rotation: f64,
}

impl AnnularSectors {
    fn valid(self) -> bool {
        valid_point(self.center)
            && valid_radius(self.radii.0, f64::MIN_POSITIVE)
            && valid_radius(self.radii.1, f64::MIN_POSITIVE)
            && (0.0..1.0).contains(&self.inner_ratio)
            && self.rotation.is_finite()
    }
}

/// One quadratic segment with round caps; chain segments for a rounded return tube.
#[derive(Clone, Copy, Debug)]
pub struct CurveStroke {
    pub points: [(f64, f64); 3],
    pub radius: f64,
    pub colors: CurveColors,
}

/// Bounded color coverage, resolved to an ordinary Sprite buffer against a fresh scene.
#[derive(Clone, Debug)]
pub struct HalfCellSurface {
    width: u16,
    height: u16,
    pixels: Vec<Option<Color>>,
}

impl HalfCellSurface {
    /// Allocates at most 128x32 cells / 8192 half pixels; zero axes remain empty.
    ///
    /// Args: `space` is available terminal columns and rows, clamped independently.
    /// Returns: An empty coverage surface; no background rectangle is painted.
    pub fn new(space: (u16, u16)) -> Self {
        let (width, height) = (space.0.min(128), space.1.min(32));
        Self {
            width,
            height,
            pixels: vec![None; usize::from(width) * usize::from(height) * 2],
        }
    }

    pub fn footprint(&self) -> Rect {
        Rect::new(0, 0, self.width, self.height)
    }

    /// Fills an ellipse with directional light/body/depth bands; outside pixels are untouched.
    ///
    /// Args: `ellipse` supplies half-cell coordinates, positive radii and colors.
    /// Returns: False without mutation for unsupported/nonfinite geometry. Offscreen is valid.
    pub fn ellipse(&mut self, ellipse: FilledEllipse) -> bool {
        if !valid_point(ellipse.center)
            || !valid_radius(ellipse.radii.0, f64::MIN_POSITIVE)
            || !valid_radius(ellipse.radii.1, f64::MIN_POSITIVE)
        {
            return false;
        }
        let bounds = self.bounds(ellipse.center, ellipse.radii);
        for y in bounds.1..bounds.3 {
            for x in bounds.0..bounds.2 {
                let dx = (f64::from(x) + 0.5 - ellipse.center.0) / ellipse.radii.0;
                let dy = (f64::from(y) + 0.5 - ellipse.center.1) / ellipse.radii.1;
                if dx * dx + dy * dy <= 1.0 {
                    let index = usize::from(y) * usize::from(self.width) + usize::from(x);
                    self.pixels[index] = Some(shade(dx, dy, ellipse.colors));
                }
            }
        }
        true
    }

    /// Paints 2..=128 equal wedges in one bounded pass, preserving hub/outside coverage.
    ///
    /// Args: `sectors` uses finite center coordinates within +/-4096, positive normal
    /// radii <=256 and inner ratio in [0, 1). `colors` is the ordered caller palette.
    /// Returns: False before mutation for invalid geometry/palette; offscreen is valid.
    /// At zero rotation, color zero starts at twelve o'clock and advances clockwise.
    /// Positive rotation turns that boundary clockwise; finite angles wrap modulo TAU.
    /// Radius and angle use normalized elliptical coordinates, preserving aspect ratio.
    /// Work is at most 8192 pixel checks with no additional allocation or clock/state input.
    pub fn annular_sectors(&mut self, sectors: AnnularSectors, colors: &[Color]) -> bool {
        if !sectors.valid() || !(2..=128).contains(&colors.len()) {
            return false;
        }
        let bounds = self.bounds(sectors.center, sectors.radii);
        let inner_squared = sectors.inner_ratio * sectors.inner_ratio;
        let rotation = sectors.rotation.rem_euclid(std::f64::consts::TAU);
        for y in bounds.1..bounds.3 {
            for x in bounds.0..bounds.2 {
                let dx = (f64::from(x) + 0.5 - sectors.center.0) / sectors.radii.0;
                let dy = (f64::from(y) + 0.5 - sectors.center.1) / sectors.radii.1;
                if (inner_squared..=1.0).contains(&(dx * dx + dy * dy)) {
                    let angle = (dx.atan2(-dy) - rotation).rem_euclid(std::f64::consts::TAU);
                    let sector = (angle / std::f64::consts::TAU * colors.len() as f64) as usize;
                    let index = usize::from(y) * usize::from(self.width) + usize::from(x);
                    self.pixels[index] = Some(colors[sector.min(colors.len() - 1)]);
                }
            }
        }
        true
    }

    /// Fills a continuous thick quadratic path, using 64 line segments and round caps.
    ///
    /// Args: `stroke` has three half-cell points and radius 0.75..=256 pixels.
    /// Returns: False without mutation for invalid geometry; valid offscreen paths are clipped.
    /// Work is bounded by 64 segments x 8192 pixels, with one bounded distance scratch buffer.
    pub fn stroke(&mut self, stroke: CurveStroke) -> bool {
        if !stroke.points.iter().copied().all(valid_point) || !valid_radius(stroke.radius, 0.75) {
            return false;
        }
        let mut nearest = vec![f64::INFINITY; self.pixels.len()];
        let mut previous = stroke.points[0];
        for step in 1..=64 {
            let next = quadratic(stroke.points, f64::from(step) / 64.0);
            self.segment(previous, next, stroke, &mut nearest);
            previous = next;
        }
        true
    }

    /// Resolves coverage to a Buffer without erasing uncovered cells or uncovered half colors.
    ///
    /// Args: `scene` is the fresh underlying buffer and `origin` is the signed Sprite origin.
    /// Returns: A bounded local Buffer; submit it through Sprite/compose with identical origin.
    /// Persistent labels must be protected in Composition, including their full wide glyphs.
    /// Resolve after lower layers; do not reuse this buffer over a different scene or origin.
    pub fn resolve(&self, scene: &Buffer, origin: (i32, i32)) -> Buffer {
        let mut buffer = Buffer::empty(self.footprint());
        for y in 0..self.height {
            for x in 0..self.width {
                let index = usize::from(y * 2) * usize::from(self.width) + usize::from(x);
                let (top, bottom) = (self.pixels[index], self.pixels[index + self.width as usize]);
                if top.is_none() && bottom.is_none() {
                    continue;
                }
                let background = underlying(scene, origin, (x, y));
                let (top, bottom) = (top.unwrap_or(background.0), bottom.unwrap_or(background.1));
                let cell = &mut buffer[(x, y)];
                cell.set_symbol("▀").set_fg(top).set_bg(bottom);
            }
        }
        buffer
    }

    fn bounds(&self, center: (f64, f64), radii: (f64, f64)) -> (u16, u16, u16, u16) {
        let limit = (f64::from(self.width), f64::from(self.height) * 2.0);
        (
            (center.0 - radii.0).floor().clamp(0.0, limit.0) as u16,
            (center.1 - radii.1).floor().clamp(0.0, limit.1) as u16,
            (center.0 + radii.0).ceil().clamp(0.0, limit.0) as u16,
            (center.1 + radii.1).ceil().clamp(0.0, limit.1) as u16,
        )
    }

    fn segment(
        &mut self,
        from: (f64, f64),
        to: (f64, f64),
        stroke: CurveStroke,
        nearest: &mut [f64],
    ) {
        let center = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
        let radii = (
            (from.0 - to.0).abs() / 2.0 + stroke.radius,
            (from.1 - to.1).abs() / 2.0 + stroke.radius,
        );
        let bounds = self.bounds(center, radii);
        for y in bounds.1..bounds.3 {
            for x in bounds.0..bounds.2 {
                let offset = segment_offset((f64::from(x) + 0.5, f64::from(y) + 0.5), from, to);
                let distance = offset.0 * offset.0 + offset.1 * offset.1;
                let index = usize::from(y) * usize::from(self.width) + usize::from(x);
                if distance <= stroke.radius * stroke.radius && distance < nearest[index] {
                    nearest[index] = distance;
                    self.pixels[index] = Some(shade(
                        offset.0 / stroke.radius,
                        offset.1 / stroke.radius,
                        stroke.colors,
                    ));
                }
            }
        }
    }
}

fn valid_point(point: (f64, f64)) -> bool {
    point.0.is_finite() && point.1.is_finite() && point.0.abs() <= 4096.0 && point.1.abs() <= 4096.0
}

fn valid_radius(radius: f64, minimum: f64) -> bool {
    radius.is_finite() && (minimum..=256.0).contains(&radius)
}

fn shade(dx: f64, dy: f64, colors: CurveColors) -> Color {
    let light = dx * 0.4 + dy * 0.8;
    if light < -0.3 {
        colors.light
    } else if light > 0.4 {
        colors.depth
    } else {
        colors.body
    }
}

fn quadratic(points: [(f64, f64); 3], t: f64) -> (f64, f64) {
    let s = 1.0 - t;
    (
        s * s * points[0].0 + 2.0 * s * t * points[1].0 + t * t * points[2].0,
        s * s * points[0].1 + 2.0 * s * t * points[1].1 + t * t * points[2].1,
    )
}

fn segment_offset(point: (f64, f64), from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
    let delta = (to.0 - from.0, to.1 - from.1);
    let length = delta.0 * delta.0 + delta.1 * delta.1;
    let t = if length == 0.0 {
        0.0
    } else {
        (((point.0 - from.0) * delta.0 + (point.1 - from.1) * delta.1) / length).clamp(0.0, 1.0)
    };
    (
        point.0 - from.0 - t * delta.0,
        point.1 - from.1 - t * delta.1,
    )
}

fn underlying(scene: &Buffer, origin: (i32, i32), position: (u16, u16)) -> (Color, Color) {
    let x = i64::from(origin.0) + i64::from(position.0);
    let y = i64::from(origin.1) + i64::from(position.1);
    if x < i64::from(scene.area.x)
        || y < i64::from(scene.area.y)
        || x >= i64::from(scene.area.right())
        || y >= i64::from(scene.area.bottom())
    {
        return (Color::Reset, Color::Reset);
    }
    let cell = &scene[(x as u16, y as u16)];
    if cell.symbol() == "▀" {
        (cell.fg, cell.bg)
    } else if cell.symbol() == "▄" {
        (cell.bg, cell.fg)
    } else if cell.symbol() == "█" {
        (cell.fg, cell.fg)
    } else {
        (cell.bg, cell.bg)
    }
}
