//! Running a network on the CPU.

use super::layer::Network;
use super::layer::Packing;
use super::parts::Part;
use super::planes;
use super::planes::Planes;

impl Network {
    /// What the network makes of each tile of a frame. The planes of a tile are one after the
    /// other, and so are those of its result. `sizes` are those of the tiles, and `taken` says for
    /// each plane that the network gets where it is in them.
    pub(crate) fn run(
        &self,
        tiles: &[Vec<f32>],
        sizes: &[[usize; 2]],
        parts: &[Part],
        taken: &[Taken],
    ) -> Vec<Vec<f32>> {
        let packed = tiles.iter().zip(sizes);
        let packed = packed.map(|(tile, size)| self.packed(tile, *size, taken));
        let made = self.program.run(packed.collect(), parts);
        let unpacked = made.iter().zip(sizes);
        unpacked
            .map(|(made, size)| self.unpacked(made, *size))
            .collect()
    }

    fn packed(&self, picture: &[f32], [width, height]: [usize; 2], taken: &[Taken]) -> Planes {
        let scale = self.packing.scale();
        let size = [width / scale, height / scale];
        let mut packed = Planes::new(size, self.program.forms[0].fours());
        for (plane, from) in taken.iter().enumerate() {
            for y in 0..size[1] {
                let row = (from.plane * height + y * scale + from.y) * width;
                let samples = picture[row + from.x..][..width - from.x]
                    .iter()
                    .step_by(scale);
                for (to, from) in packed.row_mut(plane, y).iter_mut().zip(samples) {
                    *to = *from;
                }
            }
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
#[derive(Clone, Copy, Debug)]
pub(crate) struct Taken {
    pub plane: usize,
    pub x: usize,
    pub y: usize,
}

impl Packing {
    fn place(self, plane: usize) -> Taken {
        match self {
            Self::Whole => Taken { plane, x: 0, y: 0 },
            Self::Quarters => Taken {
                plane: plane / 4,
                x: plane % 2,
                y: plane % 4 / 2,
            },
        }
    }
}
