use eframe::egui;
use std::sync::{Arc, Weak};

pub(super) type Peak = [[f32; 2]; 2];
pub(super) const EMPTY: Peak = [[f32::INFINITY, f32::NEG_INFINITY]; 2];
const BASE: usize = 64;
const CACHE_BYTES: usize = 32 * 1024 * 1024;
const MAX_SOURCES: usize = 64;
const CACHE: &str = "tandem-wave-peaks";

type CachedSources = Vec<(Weak<Vec<[f32; 2]>>, Arc<Peaks>)>;

pub(super) fn source(ctx: &egui::Context, frames: &Arc<Vec<[f32; 2]>>) -> Option<Arc<Peaks>> {
    if frames.len() < BASE {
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
        let peaks = Arc::new(Peaks::new(frames));
        let bytes = peaks.bytes();
        let mut used = cache.iter().map(|(_, peaks)| peaks.bytes()).sum::<usize>();
        while !cache.is_empty() && (cache.len() >= MAX_SOURCES || used + bytes > CACHE_BYTES) {
            used -= cache.remove(0).1.bytes();
        }
        cache.push((key, Arc::clone(&peaks)));
        Some(peaks)
    })
}

pub(super) struct Peaks(Vec<Vec<Peak>>);

pub(super) fn sample([left, right]: [f32; 2]) -> Peak {
    [[left, left], [right, right]]
}

pub(super) fn merge(a: Peak, b: Peak) -> Peak {
    std::array::from_fn(|channel| {
        [
            a[channel][0].min(b[channel][0]),
            a[channel][1].max(b[channel][1]),
        ]
    })
}

impl Peaks {
    fn new(frames: &[[f32; 2]]) -> Self {
        let base = frames
            .chunks_exact(BASE)
            .map(|chunk| chunk.iter().copied().map(sample).fold(EMPTY, merge))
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

    fn bytes(&self) -> usize {
        self.0
            .iter()
            .map(|level| level.len() * size_of::<Peak>())
            .sum()
    }

    pub(super) fn between(&self, frames: &[[f32; 2]], mut start: usize, end: usize) -> Peak {
        let mut peak = EMPTY;
        let aligned = start.next_multiple_of(BASE).min(end);
        for &frame in &frames[start..aligned] {
            peak = merge(peak, sample(frame));
        }
        start = aligned;
        for (level, peaks) in self.0.iter().enumerate().rev() {
            let span = BASE << level;
            while start.is_multiple_of(span) && end - start >= span {
                peak = merge(peak, peaks[start / span]);
                start += span;
            }
        }
        frames[start..end]
            .iter()
            .copied()
            .map(sample)
            .fold(peak, merge)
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
                samples[start..end]
                    .iter()
                    .copied()
                    .map(sample)
                    .fold(EMPTY, merge)
            );
        }
        assert_eq!(peaks.between(&samples, 73, 943), [[-0.8, 0.2], [0.05, 0.9]]);
    }
}
