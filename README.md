# PixelPro

Editor de pixel art en Rust y egui. El workspace separa el modelo y las operaciones de edición, los formatos de archivo, los componentes reutilizables de egui y los ejecutables de escritorio y web.

## Ejecutar

```powershell
cargo run
```

`.ppr` se guarda en formato binario comprimido: contiene capas, fotogramas, efectos, tiles y audio incrustado; omite los píxeles transparentes y codifica los visibles en secuencias dispersas. En escritorio, los diálogos nativos permiten abrir y guardar proyectos `.ppr`, importar PNG, añadir pistas WAV y exportar PNG, GIF o spritesheets. En web, la selección abre directamente el selector de archivos del navegador y las exportaciones se descargan con nombres predeterminados; la importación y reproducción de WAV siguen siendo exclusivas de escritorio.

## WebAssembly

Instala el target con `rustup target add wasm32-unknown-unknown` y Trunk, y ejecuta `trunk serve`. Trunk usa `index.html` para compilar y servir la aplicación web.

## Funciones

- Herramientas de lápiz, borrador, relleno contiguo, cuentagotas, línea, rectángulos, elipse, círculo relleno y selección rectangular.
- Portapapeles de selección, corte/pegado, volteo horizontal/vertical y rotación de regiones.
- Filtros de invertir, escala de grises y sepia, con aplicación a la selección o al lienzo.
- Capas con nombre, visibilidad, opacidad animada con interpolación y reordenamiento; fotogramas con duración, FPS, reproducción y onion-skin.
- Efectos no destructivos por capa: invertir, escala de grises, sepia, brillo, contraste y posterización.
- Pistas WAV asociadas a fotogramas, con audio incrustado en los proyectos y reproducción durante la animación en Windows.
- Tiles creados desde una selección y guías de rejilla configurables.
- Historial de deshacer/rehacer y persistencia de capas, efectos, animación, audio y tiles.

Atajos: `B` lápiz, `E` borrador, `G` relleno, `I` cuentagotas, `L` línea, `R` rectángulo, `M` selección, `Ctrl+C/X/V` copiar/cortar/pegar, `Ctrl+A` seleccionar todo, `Supr` borrar, `Espacio` reproducir, `Ctrl+S` guardar, `Ctrl+Z` deshacer y `Ctrl+Y` rehacer.

## Crates

- `pixelpro-core`: modelo de proyecto, capas/fotogramas, animación de opacidad, efectos, historial, dibujo, selección, filtros y tiles.
- `pixelpro-formats`: proyectos binarios `.ppr`, importación PNG, exportación PNG, GIF animado y spritesheets.
- `pixelpro-ui`: componentes reutilizables de egui (selector de herramientas, paleta y encabezados).
- `pixelpro`: aplicación de escritorio/web y composición de paneles.

Las pistas WAV no mezclan varios sonidos y solo se reproducen en Windows. Estas funciones amplían el editor, pero no representan paridad completa con Pixelorama ni incluyen todos sus formatos, herramientas y efectos.