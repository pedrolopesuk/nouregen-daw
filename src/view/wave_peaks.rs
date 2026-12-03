use eframe::egui;
use std::sync::{Arc, Weak};

type Peak = [f32; 2];
const BASE: usize = 64;
const MAX_FRAMES: usize = 4_000_000;
const MAX_SOURCES: usize = 64;
const CACHE: &str = "tandem-wave-peaks";

type CachedSources = Vec<(Weak<Vec<[f32; 2]>>, Arc<Peaks>)>;

pub(super) fn source(ctx: &egui::Context, frames: &Arc<Vec<[f32; 2]>>) -> Option<Arc<Peaks>> {
    if !(BASE..=MAX_FRAMES).contains(&frames.len()) {
        return None;
    }
    let key = Arc::downgrade(frames);
    let id = egui::Id::new(CACHE);
    ctx.data_mut(|data| {
        let cache = data.get_temp_mut_or_default::<CachedSources>(id);
        if let Some(index) = cache.iter().position(|(source, _)| source.ptr_eq(&key)) {
            let entry = cache.remove(index);
            let result = Arc::clone(&entry.1);
            cache.push(entry);
            return Some(result);
        }
        cache.retain(|(source, _)| source.strong_count() > 0);
        if cache.len() >= MAX_SOURCES {
            cache.remove(0);
        }
        let peaks = Arc::new(Peaks::new(frames));
        cache.push((key, Arc::clone(&peaks)));
        Some(peaks)
    })
}

pub(super) struct Peaks(Vec<Vec<Peak>>);

fn merge([lo, hi]: Peak, [left, right]: Peak) -> Peak {
    [lo.min(left).min(right), hi.max(left).max(right)]
}

impl Peaks {
    fn new(frames: &[[f32; 2]]) -> Self {
        let base = frames
            .chunks_exact(BASE)
            .map(|chunk| chunk.iter().copied().fold([0.0; 2], merge))
            .collect::<Vec<_>>();
        let mut levels = vec![base];
        while let Some(level) = levels.last().filter(|level| level.len() > 1) {
            let next = level
                .chunks_exact(2)
                .map(|pair| merge(pair[0], pair[1]))
                .collect();
            levels.push(next);
        }
        Self(levels)
    }

    pub(super) fn between(&self, frames: &[[f32; 2]], mut start: usize, end: usize) -> Peak {
        let mut peak = [0.0; 2];
        let aligned = start.next_multiple_of(BASE).min(end);
        for &frame in &frames[start..aligned] {
            peak = merge(peak, frame);
        }
        start = aligned;
        for (level, peaks) in self.0.iter().enumerate().rev() {
            let span = BASE << level;
            while start.is_multiple_of(span) && end - start >= span {
                peak = merge(peak, peaks[start / span]);
                start += span;
            }
        }
        frames[start..end].iter().copied().fold(peak, merge)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_peaks_preserve_transients_without_leaking_outside_the_clip() {
        let mut samples = vec![[0.05; 2]; 1055];
        samples[12] = [-1.0, 1.0];
        samples[73] = [-0.8, 0.1];
        samples[942] = [0.2, 0.9];
        let peaks = Peaks::new(&samples);
        for (start, end) in [(16, 1000), (64, 1024), (90, 1055), (942, 943), (1025, 1055)] {
            assert_eq!(
                peaks.between(&samples, start, end),
                samples[start..end].iter().copied().fold([0.0; 2], merge)
            );
        }
    }
}
