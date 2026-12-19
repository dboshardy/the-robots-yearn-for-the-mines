//! Uniform spatial grid, rebuilt every tick by counting sort.
//!
//! Items in the same cell are stored contiguously, in ascending dense index,
//! so queries visit neighbors in a fixed order regardless of thread count.

use crate::math::V2;
use rayon::prelude::*;

pub struct Grid {
    pub cell: f32,
    pub origin: V2,
    pub cols: usize,
    pub rows: usize,
    /// `start[c]..start[c + 1]` is the range of `items` in cell `c`.
    start: Vec<u32>,
    items: Vec<u32>,
    cell_of: Vec<u32>,
}

impl Grid {
    /// Grid covering the square `[-half, half]` on both axes.
    pub fn new(half_extent: f32, cell: f32) -> Grid {
        let n = ((2.0 * half_extent) / cell).ceil().max(1.0) as usize;
        Grid {
            cell,
            origin: V2::new(-half_extent, -half_extent),
            cols: n,
            rows: n,
            start: vec![0; n * n + 1],
            items: Vec::new(),
            cell_of: Vec::new(),
        }
    }

    #[inline]
    fn coords(&self, p: V2) -> (usize, usize) {
        let cx = ((p.x - self.origin.x) / self.cell) as isize;
        let cy = ((p.y - self.origin.y) / self.cell) as isize;
        (
            cx.clamp(0, self.cols as isize - 1) as usize,
            cy.clamp(0, self.rows as isize - 1) as usize,
        )
    }

    #[inline]
    pub fn cell_index(&self, p: V2) -> usize {
        let (cx, cy) = self.coords(p);
        cy * self.cols + cx
    }

    /// Rebuilds from positions. Cell lookup is parallel; the scatter is a
    /// serial pass in index order, which keeps each cell's items sorted.
    pub fn rebuild(&mut self, pos: &[V2]) {
        let mut cell_of = std::mem::take(&mut self.cell_of);
        cell_of.resize(pos.len(), 0);
        {
            let this = &*self;
            cell_of
                .par_iter_mut()
                .zip(pos.par_iter())
                .with_min_len(4096)
                .for_each(|(c, p)| *c = this.cell_index(*p) as u32);
        }
        self.start.iter_mut().for_each(|s| *s = 0);
        for &c in &cell_of {
            self.start[c as usize + 1] += 1;
        }
        for i in 1..self.start.len() {
            self.start[i] += self.start[i - 1];
        }
        self.items.resize(pos.len(), 0);
        let mut fill = self.start.clone();
        for (i, &c) in cell_of.iter().enumerate() {
            let slot = &mut fill[c as usize];
            self.items[*slot as usize] = i as u32;
            *slot += 1;
        }
        self.cell_of = cell_of;
    }

    /// Items in the cell at (cx, cy).
    #[inline]
    pub fn cell_items(&self, cx: usize, cy: usize) -> &[u32] {
        let c = cy * self.cols + cx;
        &self.items[self.start[c] as usize..self.start[c + 1] as usize]
    }

    /// Calls `f` with every item whose cell overlaps the square around `p`
    /// of half-size `r`. Callers filter by exact distance.
    #[inline]
    pub fn for_each_near(&self, p: V2, r: f32, mut f: impl FnMut(u32)) {
        let (x0, y0) = self.coords(V2::new(p.x - r, p.y - r));
        let (x1, y1) = self.coords(V2::new(p.x + r, p.y + r));
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                for &i in self.cell_items(cx, cy) {
                    f(i);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_all_neighbors_within_radius() {
        let pos: Vec<V2> = (0..400)
            .map(|i| V2::new((i % 20) as f32 * 1.5 - 15.0, (i / 20) as f32 * 1.5 - 15.0))
            .collect();
        let mut g = Grid::new(50.0, 2.0);
        g.rebuild(&pos);
        let q = V2::new(0.3, -0.7);
        let r = 4.0;
        let mut found = Vec::new();
        g.for_each_near(q, r, |i| {
            if pos[i as usize].dist(q) <= r {
                found.push(i)
            }
        });
        found.sort();
        let brute: Vec<u32> = (0..pos.len() as u32)
            .filter(|&i| pos[i as usize].dist(q) <= r)
            .collect();
        assert_eq!(found, brute);
    }
}
