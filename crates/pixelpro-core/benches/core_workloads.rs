use pixelpro_core::{History, LayerEffect, PixelData, PixelProject, Region, Rgba};
use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;

fn project_with_layers(width: usize, height: usize, layer_count: usize) -> PixelProject {
    let mut project = PixelProject::new(width, height).unwrap();
    let mut history = History::default();
    while project.layers.len() < layer_count {
        project.add_layer(&mut history);
    }

    for (layer_index, layer) in project.layers.iter_mut().enumerate() {
        layer.effects = vec![LayerEffect::Sepia, LayerEffect::Contrast(15)];
        let pixels = (0..width * height)
            .map(|index| {
                let x = index % width;
                let y = index / width;
                if (x + y + layer_index) % 4 == 0 {
                    Rgba::new((x % 255) as u8, (y % 255) as u8, 160, 255)
                } else {
                    Rgba::TRANSPARENT
                }
            })
            .collect();
        project.frames[0].cels[layer_index].pixels = Arc::new(PixelData::new(pixels));
    }
    project
}

fn report(label: &str, iterations: usize, mut operation: impl FnMut(usize)) {
    let started = Instant::now();
    for iteration in 0..iterations {
        operation(iteration);
    }
    let elapsed = started.elapsed();
    let nanoseconds_per_iteration = elapsed.as_nanos() as f64 / iterations as f64;
    if nanoseconds_per_iteration < 1_000.0 {
        println!("{label}: {iterations} iteraciones, {nanoseconds_per_iteration:.1} ns/iteración");
    } else {
        println!(
            "{label}: {iterations} iteraciones, {:.3} ms/iteración",
            nanoseconds_per_iteration / 1_000_000.0
        );
    }
}

fn main() {
    let project = project_with_layers(512, 512, 4);
    report("composite completo (512², 4 capas)", 12, |_| {
        black_box(project.composite(0));
    });
    report("composite región (128², 4 capas)", 100, |_| {
        black_box(project.composite_region(0, Region::new(128, 128, 128, 128)));
    });
    report("composite píxel (4 capas)", 100_000, |iteration| {
        black_box(project.composite_pixel(0, iteration % 512, (iteration / 512) % 512));
    });

    let mut history_project = PixelProject::new(1024, 1024).unwrap();
    let mut history = History::default();
    report("edición con historial (1024²)", 12, |iteration| {
        history_project.begin_edit(&mut history);
        history_project.set_pixel(
            iteration % 1024,
            iteration / 1024,
            Rgba::new(255, 0, 0, 255),
        );
        black_box(history_project.pixel(iteration % 1024, iteration / 1024));
    });
    println!(
        "memoria estimada del historial: {} bytes",
        history.estimated_storage_bytes()
    );
}
