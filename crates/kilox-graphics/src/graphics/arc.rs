// SPDX-License-Identifier: GPL-3.0-only
use super::{intersect, intersect_bounds, source_over, Graphics, Region, StrokeStyle};

const RAY_SCALE: i128 = 1 << 52;

impl Graphics<'_> {
    /// Fills a MIDP elliptical sector in the current color. Angles run
    /// counter-clockwise from the right and are measured in ellipse space.
    pub fn fill_arc(&mut self, bounds: Region, start_angle: i32, sweep_angle: i32) {
        if bounds.width <= 0 || bounds.height <= 0 || sweep_angle == 0 || self.state.alpha() == 0 {
            return;
        }
        let translation = self.state.translation;
        let area = intersect(bounds, translation, self.state.clip);
        if area.width == 0 || area.height == 0 {
            return;
        }

        let width = i128::from(bounds.width);
        let height = i128::from(bounds.height);
        let ellipse = (width * height).pow(2);
        let left = i128::from(bounds.x) + i128::from(translation.x);
        let top = i128::from(bounds.y) + i128::from(translation.y);
        let sector = ArcSector::partial(start_angle, sweep_angle);

        let stride = self.target.dimensions().0 as usize;
        let pixels = self.target.pixels_mut_preserving_opacity();
        let color = self.state.color;
        // Test pixel centers in the translated rectangle. Scaling the two axes
        // by the opposite diameter preserves the parametric ellipse angles.
        for y in area.origin.y as usize..area.origin.y as usize + area.height as usize {
            let dy = (height - 1 - 2 * (y as i128 - top)) * width;
            for x in area.origin.x as usize..area.origin.x as usize + area.width as usize {
                let dx = (2 * (x as i128 - left) + 1 - width) * height;
                if dx * dx + dy * dy > ellipse
                    || sector.is_some_and(|sector| !sector.contains(dx, dy))
                {
                    continue;
                }
                let index = y * stride + x;
                pixels[index] = source_over(color, pixels[index]);
            }
        }
    }

    /// Draws a MIDP arc inside inclusive bounds. A zero extent projects
    /// the selected arc onto the remaining axis.
    pub fn draw_arc(&mut self, bounds: Region, start_angle: i32, sweep_angle: i32) {
        if bounds.width < 0 || bounds.height < 0 || sweep_angle == 0 || self.state.alpha() == 0 {
            return;
        }
        let width = i64::from(bounds.width);
        let height = i64::from(bounds.height);
        let sector = ArcSector::partial(start_angle, sweep_angle);
        let x = i64::from(bounds.x);
        let y = i64::from(bounds.y);
        if height == 0 {
            let (first, last) = sector.map_or((0, width), |s| s.project_span(width, (1, 0)));
            self.draw_line_wide((x + first, y), (x + last, y));
            return;
        }
        if width == 0 {
            let (first, last) = sector.map_or((0, height), |s| s.project_span(height, (0, -1)));
            self.draw_line_wide((x, y + first), (x, y + last));
            return;
        }

        let left = x + i64::from(self.state.translation.x);
        let top = y + i64::from(self.state.translation.y);
        let area = intersect_bounds(
            (left, top),
            ((width + 1) as u32, (height + 1) as u32),
            self.state.clip,
        );
        if area.width == 0 || area.height == 0 {
            return;
        }
        let first_x = i64::from(area.origin.x) - left;
        let first_y = i64::from(area.origin.y) - top;
        let xs = first_x..first_x + i64::from(area.width);
        let ys = first_y..first_y + i64::from(area.height);
        let stride = self.target.dimensions().0 as usize;
        let pixels = self.target.pixels_mut_preserving_opacity();
        let color = self.state.color;
        let stroke = self.state.stroke_style;
        let mut plot = |x: i64, y: i64| {
            if xs.contains(&x) && ys.contains(&y) {
                if stroke == StrokeStyle::Dotted {
                    // Use the local tangent's major axis so diagonals retain
                    // gaps and clipping cannot shift the phase.
                    let normal_x = i128::from((2 * x - width).abs()) * i128::from(height).pow(2);
                    let normal_y = i128::from((2 * y - height).abs()) * i128::from(width).pow(2);
                    if !stroke.covers(if normal_x >= normal_y { y } else { x }) {
                        return;
                    }
                }
                let index = (top + y) as usize * stride + (left + x) as usize;
                pixels[index] = source_over(color, pixels[index]);
            }
        };

        let endpoints =
            sector.map(|s| [s.start, s.end].map(|(x, y)| (project(width, x), project(height, -y))));
        let mut outline = |x, y| {
            if endpoints.is_none_or(|points| !points.contains(&(x, y))) {
                plot(x, y);
            }
        };
        let row = |y| {
            crossings(width, height, y, |dx, dy| {
                sector.is_none_or(|s| s.contains(dx, -dy))
            })
        };
        let column = |x| {
            crossings(height, width, x, |dy, dx| {
                sector.is_none_or(|s| s.contains(dx, -dy))
            })
        };

        // Sample in both directions to keep steep and shallow sections joined.
        // Skip the row samples in the column pass so each pixel blends once.
        for y in ys.clone() {
            for x in row(y).into_iter().flatten() {
                outline(x, y);
            }
        }
        for x in xs.clone() {
            for y in column(x).into_iter().flatten() {
                if ys.contains(&y) && !row(y).contains(&Some(x)) {
                    outline(x, y);
                }
            }
        }
        if let Some([(sx, sy), (ex, ey)]) = endpoints {
            plot(sx, sy);
            if (sx, sy) != (ex, ey) {
                plot(ex, ey);
            }
        }
    }
}

#[derive(Clone, Copy)]
struct ArcSector {
    start: (i128, i128),
    end: (i128, i128),
    major: bool,
}

impl ArcSector {
    fn partial(start: i32, sweep: i32) -> Option<Self> {
        let sweep = i64::from(sweep);
        let start = i64::from(start) + sweep.min(0);
        (sweep.abs() < 360).then(|| Self {
            start: ray(start),
            end: ray(start + sweep.abs()),
            major: sweep.abs() > 180,
        })
    }

    fn contains(self, dx: i128, dy: i128) -> bool {
        let after_start = self.start.0 * dy - self.start.1 * dx >= 0;
        let before_end = dx * self.end.1 - dy * self.end.0 >= 0;
        if self.major {
            after_start || before_end
        } else {
            after_start && before_end
        }
    }

    fn project_span(self, extent: i64, axis: (i128, i128)) -> (i64, i64) {
        let component = |(x, y)| x * axis.0 + y * axis.1;
        let start = component(self.start);
        let end = component(self.end);
        let low = if self.contains(-axis.0, -axis.1) {
            -RAY_SCALE
        } else {
            start.min(end)
        };
        let high = if self.contains(axis.0, axis.1) {
            RAY_SCALE
        } else {
            start.max(end)
        };
        (project(extent, low), project(extent, high))
    }
}

fn project(extent: i64, unit: i128) -> i64 {
    ((i128::from(extent) * (RAY_SCALE + unit) + RAY_SCALE) / (2 * RAY_SCALE)) as i64
}

fn crossings(
    across: i64,
    along: i64,
    offset: i64,
    in_sector: impl Fn(i128, i128) -> bool,
) -> [Option<i64>; 2] {
    // The ellipse equation gives both crossings from the same doubled offset.
    let a = across as u128;
    let b_squared = (along as u128).pow(2);
    let fixed = 2 * offset - along;
    let distance = u128::from(fixed.unsigned_abs());
    let remaining = b_squared - distance * distance;
    let reach = ((a * a * remaining) / b_squared).isqrt() as i64;
    // Work in doubled coordinates and round halfway samples away from center.
    let far = (across + reach + 1) / 2;
    let near = across - far;
    // Use fixed-point directions at the ideal crossings. Quantized pixel centers
    // can fall far outside the sweep on an ellipse only one or two pixels wide.
    let direction = (remaining << 62).isqrt() as i128;
    let fixed = i128::from(fixed) << 31;
    let first = in_sector(-direction, fixed).then_some(near);
    let last = (first != Some(far) && in_sector(direction, fixed)).then_some(far);
    [first, last]
}

fn ray(degrees: i64) -> (i128, i128) {
    // sin(0..=90 degrees) rounded at scale 2^52. Reuse the same coefficients
    // on every host, with exactly equal sine and cosine on the diagonal.
    #[rustfmt::skip]
    const SINE: [i128; 91] = [
        0, 78_598_651_127_668, 157_173_360_344_801, 235_700_193_033_800,
        314_155_229_160_722, 392_514_570_561_552, 470_754_348_221_815, 548_850_729_547_309,
        626_779_925_623_747, 704_518_198_463_087, 782_041_868_234_353, 859_327_320_476_746,
        936_351_013_292_831, 1_013_089_484_519_631, 1_089_519_358_875_428, 1_165_617_355_080_100,
        1_241_360_292_946_826, 1_316_725_100_442_994, 1_391_688_820_718_164, 1_466_228_619_096_951,
        1_540_321_790_034_685, 1_613_945_764_033_743, 1_687_078_114_518_432, 1_759_696_564_666_347,
        1_831_778_994_194_100, 1_903_303_446_095_381, 1_974_248_133_329_266, 2_044_591_445_456_768,
        2_114_311_955_223_582, 2_183_388_425_087_035, 2_251_799_813_685_248, 2_319_525_282_246_538,
        2_386_544_200_937_109, 2_452_836_155_145_102, 2_518_380_951_699_081, 2_583_158_625_019_068,
        2_647_149_443_198_255, 2_710_333_914_013_531, 2_772_692_790_863_004, 2_834_207_078_628_703,
        2_894_858_039_462_670, 2_954_627_198_494_698, 3_013_496_349_459_948, 3_071_447_560_244_758,
        3_128_463_178_348_936, 3_184_525_836_262_886, 3_239_618_456_757_916, 3_293_724_258_088_129,
        3_346_826_759_102_305, 3_398_909_784_264_219, 3_449_957_468_579_869, 3_499_954_262_430_100,
        3_548_884_936_307_177, 3_596_734_585_453_834, 3_643_488_634_403_412, 3_689_132_841_419_683,
        3_733_653_302_835_026, 3_777_036_457_285_614, 3_819_269_089_842_339, 3_860_338_336_036_207,
        3_900_231_685_776_981, 3_938_936_987_163_875, 3_976_442_450_187_140, 4_012_736_650_319_414,
        4_047_808_531_995_749, 4_081_647_411_981_236, 4_114_242_982_625_227, 4_145_585_315_001_143,
        4_175_664_861_930_924, 4_204_472_460_893_187, 4_231_999_336_814_222, 4_258_237_104_740_965,
        4_283_177_772_395_136, 4_306_813_742_607_760, 4_329_137_815_633_344, 4_350_143_191_342_986,
        4_369_823_471_295_762, 4_388_172_660_687_751, 4_405_185_170_178_112, 4_420_855_817_591_649,
        4_435_179_829_497_356, 4_448_152_842_662_446, 4_459_770_905_381_437, 4_470_030_478_679_878,
        4_478_928_437_392_355, 4_486_462_071_114_449, 4_492_629_085_028_347, 4_497_427_600_601_871,
        4_500_856_156_160_691, 4_502_913_707_333_573, 4_503_599_627_370_496,
    ];
    let degrees = degrees.rem_euclid(360);
    let within_quadrant = (degrees % 90) as usize;
    let (x, y) = (SINE[90 - within_quadrant], SINE[within_quadrant]);
    match degrees / 90 {
        0 => (x, y),
        1 => (-y, x),
        2 => (-x, -y),
        _ => (y, -x),
    }
}
