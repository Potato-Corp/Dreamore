//! Тяжёлая работа на всех ядрах и потоки Bevy под неё (запуск игры, аудит 2026-12-17).
//!
//! По умолчанию у Bevy на фон (шейдеры, чанки) — четверть ядер: на 4–6 ядрах это 1–2 потока, и при запуске
//! сотня шейдеров собиралась почти по одному. Здесь фону дана половина, а у кадра потоков столько же,
//! сколько было. В игре чанков строится столько же, сколько раньше (`background`): кадр фону не уступает.

use bevy::app::{TaskPoolOptions, TaskPoolPlugin};
use bevy::tasks::ComputeTaskPool;

/// Потоков: всего, фон у Bevy по умолчанию, фон у нас, кадр.
fn split(total: usize) -> (usize, usize, usize) {
    let quarter = ((total as f32 * 0.25).round() as usize).clamp(1, 4);
    let frame = total.saturating_sub(quarter * 2).max(1);
    (quarter, (total / 2).clamp(1, 8), frame)
}

pub fn pools() -> TaskPoolPlugin {
    let (_, mut back, mut frame) = split(bevy::tasks::available_parallelism());
    // Замер: DREAMORE_THREADS=<кадр>,<фон>.
    if let Some((a, b)) = std::env::var("DREAMORE_THREADS").ok().and_then(|v| v.split_once(',').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))) {
        (frame, back) = (a, b);
    }
    let mut o = TaskPoolOptions::default();
    (o.async_compute.min_threads, o.async_compute.max_threads) = (back, back);
    (o.compute.min_threads, o.compute.max_threads) = (frame, frame);
    TaskPoolPlugin { task_pool_options: o }
}

/// Сколько фоновых задач одновременно, чтобы не мешать кадру.
pub fn background() -> usize {
    split(bevy::tasks::available_parallelism()).0
}

/// `f` от каждого элемента на всех ядрах, ответы в том же порядке. Ждёт конца.
pub fn map<T: Send, R: Send + 'static>(items: Vec<T>, f: impl Fn(T) -> R + Sync) -> Vec<R> {
    if items.len() < 2 {
        return items.into_iter().map(f).collect();
    }
    let f = &f;
    ComputeTaskPool::get_or_init(Default::default).scope(|s| {
        for i in items {
            s.spawn(async move { f(i) });
        }
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn map_keeps_order() {
        assert_eq!(super::map((0..500).collect(), |i: i32| i * 2), (0..1000).step_by(2).collect::<Vec<_>>());
        assert!(super::map(Vec::<i32>::new(), |i| i).is_empty());
    }

    #[test]
    fn frame_keeps_its_threads() {
        assert_eq!(super::split(16), (4, 8, 8));
        assert_eq!(super::split(8), (2, 4, 4));
        assert_eq!(super::split(4), (1, 2, 2));
        assert_eq!(super::split(1), (1, 1, 1));
    }
}
