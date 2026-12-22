use super::*;
use std::path::Path;

// Compare small patches to the background on both sides of the same row.
// Keep only the connected shape nearest the centre. A busy background can
// make this inconclusive, in which case callers must report the uncertainty.
pub(super) struct Shape {
    pub fill: f64,
    pub shift: f64,
    pub horizontal: f64,
    pub symmetry: f64,
    pub cut: bool,
}

pub(super) fn measure(path: &Path, block: bool) -> Result<Option<Shape>> {
    let image = ocr::Image::open(path).map_err(|e| Error::msg(e.to_string()))?;
    let width = image.width() as usize;
    let height = image.height() as usize;
    let step = (height / 150).max(1);
    let (cols, rows) = (width / step, height / step);
    if cols < 32 || rows < 32 {
        return Ok(None);
    }
    let patch = |x: usize, y: usize| {
        let mut rgb = [0i32; 3];
        for j in y * step..(y + 1) * step {
            for i in x * step..(x + 1) * step {
                let start = (j * width + i) * 4;
                for (c, sum) in rgb.iter_mut().enumerate() {
                    *sum += image.rgba()[start + c] as i32
                }
            }
        }
        rgb.map(|sum| sum / (step * step) as i32)
    };
    let mut mask = vec![false; cols * rows];
    for y in 0..rows {
        let mut samples: Vec<_> = (1..=8)
            .flat_map(|k| [patch(k * cols / 32, y), patch(cols - 1 - k * cols / 32, y)])
            .collect();
        let bg: [i32; 3] = from_fn(|c| {
            samples.sort_unstable_by_key(|p| p[c]);
            samples[8][c]
        });
        for x in 1..cols - 1 {
            let color = patch(x, y);
            mask[y * cols + x] = (0..3).any(|c| (color[c] - bg[c]).abs() > 42);
        }
    }
    if block {
        trim_horizon(&mut mask, cols, rows);
    }
    Ok(component(mask, cols, rows))
}

// The sky/ground boundary can connect a thin strip all the way from
// the image edge to a block. Stop at the first solid column.
fn trim_horizon(mask: &mut [bool], cols: usize, rows: usize) {
    for right in [false, true] {
        for i in 1..cols / 2 {
            let x = if right { cols - 1 - i } else { i };
            let mut run = 0;
            let mut thick = false;
            for y in 0..rows {
                run = if mask[y * cols + x] { run + 1 } else { 0 };
                if run >= 3 {
                    thick = true;
                    break;
                }
            }
            if thick {
                break;
            }
            for y in 0..rows {
                mask[y * cols + x] = false;
            }
        }
    }
}

fn component(mut mask: Vec<bool>, cols: usize, rows: usize) -> Option<Shape> {
    let original = mask.clone();
    let mut best = None;
    let mut area = 0;
    for start in 0..mask.len() {
        if !mask[start] {
            continue;
        }
        let mut stack = vec![start];
        let mut reflected = 0;
        let (mut left, mut right, mut top, mut bottom, mut count) = (cols, 0, rows, 0, 0);
        while let Some(i) = stack.pop() {
            if !std::mem::take(&mut mask[i]) {
                continue;
            }
            let (x, y) = (i % cols, i / cols);
            reflected += usize::from(original[y * cols + cols - 1 - x]);
            left = left.min(x);
            right = right.max(x);
            top = top.min(y);
            bottom = bottom.max(y);
            count += 1;
            stack.extend([i - 1, i + 1]);
            if y > 0 {
                stack.push(i - cols)
            }
            if y + 1 < rows {
                stack.push(i + cols)
            }
        }
        if count > area
            && count > cols * rows / 500
            && left < cols / 2
            && right >= cols / 2
            && top < rows * 3 / 5
            && bottom > rows * 2 / 5
            && right - left < cols * 9 / 10
        {
            area = count;
            let fill = ((right - left + 1) as f64 / cols as f64)
                .max((bottom - top + 1) as f64 / rows as f64);
            best = Some(Shape {
                fill,
                horizontal: (left + right + 1) as f64 / (2. * cols as f64) - 0.5,
                shift: 0.5 - (top + bottom + 1) as f64 / (2. * rows as f64),
                symmetry: reflected as f64 / (2 * count - reflected) as f64,
                cut: top == 0 || bottom + 1 >= rows || left == 1 || right + 2 >= cols,
            });
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horizon_does_not_make_a_door_touch_the_frame() {
        let mut pixels = vec![false; 100 * 100];
        for row in 15..85 {
            pixels[row * 100 + 40..row * 100 + 60].fill(true);
        }
        pixels[2550..2599].fill(true);
        trim_horizon(&mut pixels, 100, 100);
        let shape = component(pixels, 100, 100).unwrap();
        assert!(!shape.cut);
        assert_eq!(shape.horizontal, 0.);
    }

    #[test]
    fn ignores_background_noise_and_checks_reflected_shape() {
        let mut pixels = vec![false; 100 * 100];
        pixels[2] = true;
        for y in 20..80 {
            pixels[y * 100 + 35..y * 100 + 65].fill(true);
        }
        let shape = component(pixels.clone(), 100, 100).unwrap();
        assert_eq!(shape.fill, 0.6);
        assert!(!shape.cut);
        assert_eq!(shape.symmetry, 1.);
        assert_eq!(shape.shift, 0.);
        assert_eq!(shape.horizontal, 0.);
        for y in 0..80 {
            pixels[y * 100 + 10..y * 100 + 36].fill(true);
        }
        let shape = component(pixels, 100, 100).unwrap();
        assert!(shape.symmetry < 0.62);
        assert!(shape.horizontal < -0.1);
        assert!(shape.cut);
        assert!(component(vec![false; 100 * 100], 100, 100).is_none());
    }
}
