//! Running a network on the CPU.

use super::layer::Network;
use super::layer::Packing;
use super::parts::Part;
use super::planes;
use super::planes::Planes;

impl Network {
    /// What the network makes of each tile of a frame. The planes of a tile are one after the
    /// other, and so are those of its result. `sizes` are those of the tiles.
    pub(crate) fn run(
        &self,
        tiles: &[Vec<f32>],
        sizes: &[[usize; 2]],
        parts: &[Part],
        strength: f32,
    ) -> Vec<Vec<f32>> {
        let packed = tiles.iter().zip(sizes);
        let packed = packed.map(|(tile, size)| self.packed(tile, *size, strength));
        let made = self.program.run(packed.collect(), parts);
        let unpacked = made.iter().zip(sizes);
        unpacked
            .map(|(made, size)| self.unpacked(made, *size))
            .collect()
    }

    fn packed(&self, picture: &[f32], [width, height]: [usize; 2], strength: f32) -> Planes {
        let scale = self.packing.scale();
        let size = [width / scale, height / scale];
        let mut packed = Planes::new(size, self.packing.fours(self.planes));
        for y in 0..size[1] {
            for plane in 0..self.packing.strength_plane(self.planes) {
                let from = self.packing.place(plane);
                let row = (from.plane * height + y * scale + from.y) * width;
                let samples = picture[row + from.x..][..width - from.x]
                    .iter()
                    .step_by(scale);
                for (to, from) in packed.row_mut(plane, y).iter_mut().zip(samples) {
                    *to = *from;
                }
            }
            let plane = self.packing.strength_plane(self.planes);
            packed.row_mut(plane, y).fill(strength);
        }
        packed
    }

    /// `size` is that of the part of the frame before.
    fn unpacked(&self, made: &Planes, size: [usize; 2]) -> Vec<f32> {
        let [width, height] = size.map(|side| side * self.enlarges());
        let scale = self.made_as.scale();
        let mut picture = vec![0.0; width * height * self.planes];
        for plane in 0..self.made_as.strength_plane(self.planes) {
            let to = self.made_as.place(plane);
            for y in 0..made.size[1] {
                let row = (to.plane * height + y * scale + to.y) * width;
                let samples = picture[row + to.x..].iter_mut().step_by(scale);
                for (to, from) in samples.zip(made.row(plane, y)) {
                    *to = *from;
                }
            }
        }
        if self.is_held {
            for sample in &mut picture {
                *sample = planes::held(*sample);
            }
        }
        picture
    }
}

/// Which samples of a picture a plane has: every second one in every second row, if the network
/// takes quarters, beginning at this place.
struct First {
    plane: usize,
    x: usize,
    y: usize,
}

impl Packing {
    fn place(self, plane: usize) -> First {
        match self {
            Self::Whole => First { plane, x: 0, y: 0 },
            Self::Quarters => First {
                plane: plane / 4,
                x: plane % 2,
                y: plane % 4 / 2,
            },
        }
    }
}
