//! Run two ONNX models: find palms, then find each hand's landmarks.

use std::{error::Error, io, path::Path};

use image::{RgbImage, imageops};
use ort::{session::Session, session::SessionOutputs, value::Tensor};

type Point = (i32, i32);

const PALM_SIZE: usize = 192;
const LANDMARK_SIZE: usize = 224;
const PALM_COORDS: usize = 18;
const MAX_HANDS: usize = 2;
const PALM_OVERLAP_THRESHOLD: f32 = 0.3;
pub(super) const LANDMARK_COUNT: usize = 21;

pub(super) struct HandModel {
    palm: Session,
    landmarks: Session,
    palm_input: Tensor<f32>,
    landmark_input: Tensor<f32>,
    anchors: Vec<[f32; 2]>,
}

#[derive(Debug)]
pub(super) struct HandPrediction {
    pub(super) landmarks: Option<[Point; LANDMARK_COUNT]>,
}

impl HandModel {
    pub(super) fn load(directory: &Path) -> Result<Self, Box<dyn Error>> {
        let palm_path = directory.join("palm_detection.onnx");
        let landmarks_path = directory.join("hand_landmark_lite.onnx");
        for path in [&palm_path, &landmarks_path] {
            if !path.is_file() {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    format!(
                        "Missing {}. See README.md for model downloads.",
                        path.display()
                    ),
                )
                .into());
            }
        }
        // Load a session for each model. A session runs an ONNX model.
        let palm = Session::builder()?
            .with_intra_threads(2)?
            .commit_from_file(palm_path)?;
        let landmarks = Session::builder()?
            .with_intra_threads(2)?
            .commit_from_file(landmarks_path)?;

        // Create the input arrays using the shapes expected by each model.
        let palm_input = Tensor::from_array((
            [1, PALM_SIZE, PALM_SIZE, 3],
            vec![0.0; PALM_SIZE * PALM_SIZE * 3],
        ))?;
        let landmark_input = Tensor::from_array((
            [1, 3, LANDMARK_SIZE, LANDMARK_SIZE],
            vec![0.0; LANDMARK_SIZE * LANDMARK_SIZE * 3],
        ))?;

        Ok(Self {
            palm,
            landmarks,
            palm_input,
            landmark_input,
            anchors: palm_anchors(),
        })
    }

    pub(super) fn predict(
        &mut self,
        frame: &RgbImage,
    ) -> Result<Vec<HandPrediction>, Box<dyn Error>> {
        // The palm model finds the approximate hand locations in one pass.
        let palms = self.detect_palms(frame)?;
        let mut predictions = Vec::with_capacity(palms.len());
        for palm in palms {
            // The landmark model predicts 21 points inside each rotated hand crop.
            let landmarks = self.detect_landmarks(frame, &palm.crop)?;
            predictions.push(HandPrediction { landmarks });
        }
        Ok(predictions)
    }

    fn detect_palms(&mut self, frame: &RgbImage) -> Result<Vec<PalmDetection>, Box<dyn Error>> {
        // Fit the entire frame into a square without stretching it.
        let letterbox = Square {
            center: [frame.width() as f32 / 2.0, frame.height() as f32 / 2.0],
            side: frame.width().max(frame.height()) as f32,
            rotation: [0.0, 1.0],
        };

        // NHWC stores red, green, and blue together for each pixel.
        // Reuse the tensor for every frame to avoid a new allocation.
        let (_, input) = self.palm_input.extract_tensor_mut();
        for y in 0..PALM_SIZE {
            for x in 0..PALM_SIZE {
                let color = letterbox.sample(frame, PALM_SIZE, x, y);
                let index = (y * PALM_SIZE + x) * 3;
                input[index] = color[0];
                input[index + 1] = color[1];
                input[index + 2] = color[2];
            }
        }

        let outputs = self.palm.run(ort::inputs![&self.palm_input])?;
        let boxes = output(&outputs, "Identity", self.anchors.len() * PALM_COORDS)?;
        let scores = output(&outputs, "Identity_1", self.anchors.len())?;

        // Logit 0 represents probability 0.5. First keep confident candidates.
        let mut candidates = Vec::new();
        for (index, &score) in scores.iter().enumerate() {
            if score.is_finite() && score >= 0.0 {
                candidates.push(index);
            }
        }
        // Sort candidate indices from highest confidence to lowest confidence.
        candidates.sort_unstable_by(|&a, &b| scores[b].total_cmp(&scores[a]));

        // Non-maximum suppression keeps one candidate per palm when anchors overlap.
        let mut palms: Vec<PalmDetection> = Vec::with_capacity(MAX_HANDS);
        for index in candidates {
            let box_start = index * PALM_COORDS;
            let coordinates = &boxes[box_start..box_start + PALM_COORDS];
            let Some(palm) = decode_palm(coordinates, self.anchors[index], &letterbox) else {
                continue;
            };
            let mut is_duplicate = false;
            for selected in &palms {
                let overlap = intersection_over_union(selected.bounds, palm.bounds);
                if overlap > PALM_OVERLAP_THRESHOLD {
                    is_duplicate = true;
                    break;
                }
            }
            if is_duplicate {
                continue;
            }
            palms.push(palm);
            if palms.len() == MAX_HANDS {
                break;
            }
        }
        Ok(palms)
    }

    fn detect_landmarks(
        &mut self,
        frame: &RgbImage,
        crop: &Square,
    ) -> Result<Option<[Point; LANDMARK_COUNT]>, Box<dyn Error>> {
        // NCHW stores all reds first, then all greens, then all blues.
        let (_, input) = self.landmark_input.extract_tensor_mut();
        let plane_size = LANDMARK_SIZE * LANDMARK_SIZE;
        for y in 0..LANDMARK_SIZE {
            for x in 0..LANDMARK_SIZE {
                let color = crop.sample(frame, LANDMARK_SIZE, x, y);
                let index = y * LANDMARK_SIZE + x;
                input[index] = color[0];
                input[plane_size + index] = color[1];
                input[2 * plane_size + index] = color[2];
            }
        }

        let outputs = self.landmarks.run(ort::inputs![&self.landmark_input])?;
        let confidence = output(&outputs, "Identity_1", 1)?[0];
        // A missing numeric confidence (NaN) also fails the threshold.
        if confidence < 0.75 || confidence.is_nan() {
            return Ok(None);
        }

        let coordinates = output(&outputs, "Identity", LANDMARK_COUNT * 3)?;
        if coordinates.iter().any(|value| !value.is_finite()) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid landmarks").into());
        }

        // Each landmark has x, y, and z. Only x and y are needed for the 2D display.
        let mut landmarks = [(0, 0); LANDMARK_COUNT];
        for (index, landmark) in landmarks.iter_mut().enumerate() {
            let x = coordinates[index * 3] / LANDMARK_SIZE as f32;
            let y = coordinates[index * 3 + 1] / LANDMARK_SIZE as f32;
            let position = crop.project(x, y);
            *landmark = pixel(frame, position);
        }
        Ok(Some(landmarks))
    }
}

// Decode a palm in floating-point frame coordinates before clipping for display.
fn decode_palm(
    palm: &[f32],
    [anchor_x, anchor_y]: [f32; 2],
    letterbox: &Square,
) -> Option<PalmDetection> {
    let scale = letterbox.side / PALM_SIZE as f32;
    let model_size = PALM_SIZE as f32;
    let center = letterbox.project(
        (anchor_x + palm[0]) / model_size,
        (anchor_y + palm[1]) / model_size,
    );
    let width = palm[2] * scale;
    let height = palm[3] * scale;
    if width <= 0.0 || height <= 0.0 || palm.iter().any(|value| !value.is_finite()) {
        return None;
    }
    let bounds = [
        [center[0] - width / 2.0, center[1] - height / 2.0],
        [center[0] + width / 2.0, center[1] + height / 2.0],
    ];
    let wrist = letterbox.project(
        (anchor_x + palm[4]) / model_size,
        (anchor_y + palm[5]) / model_size,
    );
    let middle = letterbox.project(
        (anchor_x + palm[8]) / model_size,
        (anchor_y + palm[9]) / model_size,
    );

    // Rotate around the wrist-to-middle-knuckle direction and expand to include fingers.
    let dx = middle[0] - wrist[0];
    let dy = middle[1] - wrist[1];
    let angle = dy.atan2(dx) + std::f32::consts::FRAC_PI_2;
    let (sin, cos) = angle.sin_cos();
    let crop = Square {
        center: [
            center[0] + sin * height / 2.0,
            center[1] - cos * height / 2.0,
        ],
        side: 2.6 * width.max(height),
        rotation: [sin, cos],
    };

    Some(PalmDetection { bounds, crop })
}

fn intersection_over_union(a: [[f32; 2]; 2], b: [[f32; 2]; 2]) -> f32 {
    // IoU = overlapping area / total covered area.
    // A larger value means the boxes overlap more.
    let overlap_width = (a[1][0].min(b[1][0]) - a[0][0].max(b[0][0])).max(0.0);
    let overlap_height = (a[1][1].min(b[1][1]) - a[0][1].max(b[0][1])).max(0.0);
    let intersection = overlap_width * overlap_height;
    let area_a = (a[1][0] - a[0][0]) * (a[1][1] - a[0][1]);
    let area_b = (b[1][0] - b[0][0]) * (b[1][1] - b[0][1]);
    let union = area_a + area_b - intersection;
    intersection / union
}

// The palm model supplies both a bounding box and a crop for the second model.
struct PalmDetection {
    bounds: [[f32; 2]; 2],
    crop: Square,
}

struct Square {
    center: [f32; 2],
    side: f32,
    rotation: [f32; 2],
}

impl Square {
    fn project(&self, x: f32, y: f32) -> [f32; 2] {
        let x = (x - 0.5) * self.side;
        let y = (y - 0.5) * self.side;
        let [sin, cos] = self.rotation;
        [
            self.center[0] + x * cos - y * sin,
            self.center[1] + x * sin + y * cos,
        ]
    }

    // Convert one model-input pixel into a normalized RGB color from the frame.
    fn sample(&self, frame: &RgbImage, size: usize, x: usize, y: usize) -> [f32; 3] {
        let normalized_x = (x as f32 + 0.5) / size as f32;
        let normalized_y = (y as f32 + 0.5) / size as f32;
        let [frame_x, frame_y] = self.project(normalized_x, normalized_y);

        // Pixels outside the image become black padding.
        let color = imageops::interpolate_bilinear(frame, frame_x - 0.5, frame_y - 0.5)
            .unwrap_or(image::Rgb([0, 0, 0]));
        [
            f32::from(color[0]) / 255.0,
            f32::from(color[1]) / 255.0,
            f32::from(color[2]) / 255.0,
        ]
    }
}

fn palm_anchors() -> Vec<[f32; 2]> {
    // The detector predicts two fixed-size anchors per stride-8 cell and six per stride-16 cell.
    let mut anchors = Vec::with_capacity(2016);
    for (stride, repeats) in [(8, 2), (16, 6)] {
        for y in 0..PALM_SIZE / stride {
            for x in 0..PALM_SIZE / stride {
                let center = [
                    (x * stride + stride / 2) as f32,
                    (y * stride + stride / 2) as f32,
                ];
                for _ in 0..repeats {
                    anchors.push(center);
                }
            }
        }
    }
    anchors
}

fn output<'a>(
    outputs: &'a SessionOutputs<'_>,
    name: &str,
    len: usize,
) -> Result<&'a [f32], Box<dyn Error>> {
    let value = outputs.get(name).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Missing ONNX output {name}"),
        )
    })?;
    let (_, values) = value.try_extract_tensor::<f32>()?;
    if values.len() != len {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Unexpected size for ONNX output {name}"),
        )
        .into());
    }
    Ok(values)
}

fn pixel(frame: &RgbImage, [x, y]: [f32; 2]) -> Point {
    (
        (x.floor() as i32).clamp(0, frame.width() as i32 - 1),
        (y.floor() as i32).clamp(0, frame.height() as i32 - 1),
    )
}
