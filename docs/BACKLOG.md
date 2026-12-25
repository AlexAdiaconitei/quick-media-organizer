# Backlog: workspaces, editor de clips y organización

Fecha: 2026-12-24. Base revisada: `main` en `b2a40d7`.
Prompt para ejecutarlo con agentes: [ORCHESTRATION-PROMPT.md](ORCHESTRATION-PROMPT.md).

Los números de línea corresponden a `b2a40d7`. Si el código se ha movido, manda el
nombre de la función.

## 1. Qué se quiere conseguir

1. Abrir la app y ver siempre lo mismo: splash breve y un menú con las carpetas ya
   trabajadas. Sin parpadeos ni aperturas automáticas que a veces fallan.
2. Quitar partes de un vídeo largo y obtener uno más corto. Caso guía: un partido de
   2 h del que sobran calentamiento, media parte y pospartido.
3. Sacar varios clips de un mismo vídeo.
4. Hacer lo anterior arrastrando, viendo y ajustando sobre una línea de tiempo.
5. Organizar carpetas con miles de elementos con cuadrícula, filtros, selección
   múltiple y arrastre a carpetas.
6. Que quede claro qué archivos escribe la app, dónde y por qué.

## 2. Reglas para todas las tareas

- **Nunca** `git push`, tags, releases ni PR. Todo es local. La regla
  `.cursor/rules/git-release.mdc` (subir equivale a release) no se aplica aquí.
- Cada tarea parte de la rama local `main`, no de `origin/main`, que se quedará atrás.
- Commits con `git ofh commit -m "type(scope): subject"`: Conventional Commits, asunto de
  72 caracteres como máximo y sin trailers de atribución. El hook global `commit-msg`
  rechaza lo demás. No se usa `--no-verify` ni `OFH_SKIP`.
- No se cambia la versión. Lo visible para el usuario va a `CHANGELOG.md`, en
  `[Unreleased]`.
- Todo texto de interfaz va en `en` y `es`. El backend devuelve claves, no frases.
- No se usan archivos reales del usuario en pruebas, ni su
  `%APPDATA%/com.ferranvidal.quick-media-organizer`. Desde F1 existe `QMO_DATA_DIR`.
- Ninguna operación destruye el original sin copia recuperable. Se escribe a un temporal,
  se verifica y se renombra.
- Se conservan los atajos de teclado actuales, salvo lo que diga la tarea.

### Comprobaciones obligatorias

```text
pnpm check
pnpm test
cargo fmt --all -- --check                    (en src-tauri)
cargo clippy --all-targets -- -D warnings     (en src-tauri)
cargo test                                    (en src-tauri)
```

Punto de partida en verde: 84 tests de Rust, 34 de Vitest y 20 de scripts. Las tareas con
interfaz añaden capturas de los estados que tocan, en `en` y `es`, a 900×600 (tamaño
mínimo de ventana) y a 1320×900.

## 3. Hallazgos de la revisión

**Medido** significa ejecutado en este equipo. **Código** significa deducido leyendo el
código: la tarea debe reproducirlo con un test antes de corregirlo.

### Arranque y workspaces

| ID | Hallazgo | Evidencia |
|---|---|---|
| H1 | Las reglas parpadean al abrir porque `showWelcome` nace en `true` y solo se corrige cuando responde `get_app_settings`. | Código, `+page.svelte:62` y `:244` |
| H2 | Las reglas vuelven en cada arranque si no se marca "No volver a mostrar". Pulsar "Empezar" no basta. | Código, `finishWelcome`, `+page.svelte:636` |
| H3 | "A veces abre el último workspace y a veces no": se reabre `last_folder_path`, pero `open_folder` devuelve error si ya no queda media en la carpeta. Un álbum terminado, movido o en un disco desconectado acaba en un aviso y la pantalla vacía. | Código, `state.rs:106`, `+page.svelte:252` |
| H4 | Abrir una carpeta que falla estropea la que estaba abierta: `open_folder` vacía deshacer, contadores y procesados antes de escanear. La siguiente acción guarda ese vacío en la sesión anterior y se pierde su historial. | Código, `state.rs:88-108` |
| H5 | Los comandos síncronos de Tauri corren en el hilo principal. `BatchPanel` pide `get_ffmpeg_capabilities` al montarse, aunque esté cerrado. Son 3 consultas y hasta 9 codificaciones de prueba en serie, cada una con 15 s de límite. | Medido: unos 3 s sumados. Código: `BatchPanel.svelte`, `ensureInitialized` en `onMount` |
| H6 | También bloquean la ventana `open_folder`, `resolve_video_preview`, `trim_current_video`, `check_ffmpeg`, `scan_folder_media`, `describe_media_paths` y `start_batch_job`. | Código, `commands.rs` |

### Archivos y metadatos

| ID | Hallazgo | Evidencia |
|---|---|---|
| H7 | El estado está repartido sin criterio visible: preferencias, checkpoints, logs y vídeos de previsualización en AppData; sesión y copias en `.quick-media-organizer/` dentro del álbum. En Windows el punto inicial no oculta la carpeta. | Código |
| H8 | Las copias de `trim-backups/` y `batch-backups/` no se borran nunca, ni cuando su entrada sale del historial (límite de 100). Recortar un vídeo de 5 GB deja 5 GB ocupados. | Código: no hay ninguna limpieza |
| H9 | `session.json` guarda rutas absolutas. Mover el álbum o cambiar la letra de unidad rompe posición, procesados y deshacer. | Código, `models.rs`, `SessionData` |
| H10 | `session.json` se reescribe entero en cada acción, incluido saltar, y los errores al guardar se descartan. | Código, `persist_session_best_effort` |
| H11 | Un `session.json` corrupto se ignora sin copia ni aviso. `settings.json` sí la guarda. | Código, `session.rs`, `load_session` |
| H12 | La caché de previsualización está en AppData Roaming y no en la carpeta de caché local. | Código, `commands.rs:268` |

### Vídeo

| ID | Hallazgo | Evidencia |
|---|---|---|
| H13 | **El recorte actual puede dejar segundos de audio sin imagen.** `trim_lossless` pone `-ss` después de `-i` con `-c copy`, así que se descarta el vídeo hasta el siguiente keyframe pero no el audio. | Medido: con un keyframe cada 10 s, el vídeo empieza 6,02 s tarde |
| H14 | Ese orden además obliga a leer el archivo desde el principio. | Medido, 4,6 GB: 9,5 s frente a 4,3 s con `-ss` antes de `-i` |
| H15 | El recorte hace antes una copia completa del original, cuando bastaría renombrar en el mismo volumen. Todo ocurre con el mutex global tomado, sin progreso ni cancelación. | Medido: 11 s para copiar 4,6 GB |
| H16 | Un vídeo no nativo (`.mkv`, `.avi`) cuya copia de previsualización pese más de 1,5 GB nunca se ve: `prune_preview_cache` borra la que acaba de crear. | Código, `video.rs:701` |
| H17 | La previsualización solo cambia el contenedor. Si WebView2 no puede decodificar el códec (por ejemplo HEVC sin la extensión), no hay alternativa dentro de la app. | Código, `resolve_video_preview` |
| H18 | Solo hay un rango por vídeo, en una barra de unos 300 px. En un vídeo de 2 h cada píxel son 24 s. Los tiempos no muestran horas. | Código, `VideoTrimPanel.svelte` |
| H19 | Mientras corre un lote no se puede organizar nada, aunque sean archivos distintos. | Código, `workspaceDisabled` |
| H20 | No se aceptan `.mts`, `.m2ts`, `.ts`, `.webm` ni `.mpg`, habituales en cámaras. | Código, `media.rs:14` |

### Organización

| ID | Hallazgo | Evidencia |
|---|---|---|
| H21 | La carpeta destino se desactiva tras cada archivo y al saltar. La documentación dice que sigue activa hasta pulsar Esc. Hoy hace falta Ctrl+F para cada foto. | Código, `state.rs:426`, `:234`, `:250`; `organizing.mdx` |
| H22 | La tecla `Supr` está documentada y no hace nada. | Código, `handleKeydown` |
| H23 | `[` y `]` no funcionan con el foco en el nombre, que lo recupera en cada archivo, ni tras hacer clic en el vídeo. | Código, `handleKeydown` |
| H24 | No hay vista general: solo se ve un elemento cada vez. No hay filtros, orden inverso, orden por tamaño ni selección múltiple. | Código |
| H25 | La cuadrícula del lote carga las imágenes originales a tamaño completo, sin virtualizar, y los vídeos no tienen miniatura. | Código, `BatchSelectGrid.svelte` |
| H26 | Abrir una carpeta recorre el árbol completo entre 2 y 4 veces. El escaneo recursivo entra en las carpetas ignoradas y descarta después. | Código, `media.rs`, `open_folder` |
| H27 | Los vídeos no tienen fecha de captura, duración ni dimensiones, y se ordenan por fecha de modificación. | Código, `enrich_item_metadata` |
| H28 | WebView2 no decodifica HEIC de serie, así que las fotos de iPhone pueden no verse en Windows. | Por confirmar en O1 |

### Base del código

| ID | Hallazgo |
|---|---|
| H29 | `+page.svelte` (1201 líneas), `app.css` (2182), `state.rs` (1214), `commands.rs` (1110) e `i18n.ts` (761) concentran casi todo. Dos tareas en paralelo chocarían siempre ahí. |
| H30 | Dos instancias comparten AppData, y el puerto 1420 es fijo con `strictPort`. Dos agentes probando a la vez se pisarían, y también pisarían la app instalada. |

## 4. Decisiones de diseño

Son los valores por defecto para poder trabajar sin parar. Si uno resulta inviable, el
coordinador elige la alternativa más cercana y la apunta en `docs/DECISIONS.md`, que el usuario
revisa al final. Los workers no los cambian por su cuenta.

- **D1. Inicio.** La app abre siempre en Inicio, con los workspaces recientes. No reabre
  una carpeta por su cuenta. `Enter` abre el último, que aparece seleccionado.
- **D2. Estado centralizado.** Sesiones y registro de workspaces viven en AppData. Dentro
  del álbum solo quedan cosas con motivo: `_deleted/` y copias de vídeos reemplazados,
  que deben estar en el mismo volumen para poder renombrar en lugar de copiar.
- **D3. No destructivo.** Quitar partes y sacar clips crean archivos nuevos. Reemplazar el
  original es una opción explícita, con copia y deshacer.
- **D4. Corte rápido por defecto.** Sin recodificar, con el inicio ajustado al keyframe
  anterior. La interfaz enseña el punto real. "Corte exacto" recodifica y es opcional.
- **D5. Un solo modelo.** Quitar partes y sacar clips usan la misma lista de segmentos.
  Cambia la salida: un archivo unido o varios.
- **D6. Un solo sistema de trabajos.** Convertir y cortar comparten cola, progreso,
  cancelación y reanudación.

### 4.1 Archivos en disco

```text
<app_data_dir>/                       (Roaming en Windows)
  settings.json                       preferencias, con schema_version
  workspaces.json                     registro: id, ruta, nombre, fechas, fijado, resumen
  workspaces/<id>/session.json        cola, deshacer y contadores; rutas relativas
  workspaces/<id>/edits/<hash>.json   ediciones de vídeo sin exportar
  jobs/                               checkpoints de trabajos
  logs/
<app_cache_dir>/                      (Local en Windows; se puede borrar entera)
  previews/  thumbnails/  filmstrips/  capabilities.json
<álbum>/
  _deleted/                           papelera visible, solo si se borra algo
  .quick-media-organizer/backups/     solo si se reemplaza un original; oculta en Windows
```

### 4.2 Método de corte

Se probaron cuatro formas con ffmpeg 9.0 y H.264 con B-frames, un keyframe cada 10 s:

| Método | Resultado |
|---|---|
| `-i` y luego `-ss` (actual) | Vídeo 6 s tarde respecto al audio |
| Demuxer `concat` con `inpoint`/`outpoint`, una pasada | Avisos de DTS no monótono en la unión |
| Segmentos `.ts` y `concat` | Sin avisos, pero `.ts` limita los códecs |
| **Segmentos `.mkv` y `concat`** | **Sin avisos, sin huecos, duración correcta** |

Método elegido para unir: por cada rango,
`ffmpeg -ss <keyframe + 2 ms> -to <fin> -i <src> -c copy -avoid_negative_ts make_zero seg.mkv`,
y después `-f concat -c copy` al contenedor final. Los 2 ms importan: sin ellos, ffmpeg
puede saltar al keyframe anterior y añadir 10 s. Para clips separados se escribe cada
rango directamente.

Referencias medidas con un vídeo de 2 h y 4,6 GB: unir dos rangos (75 min, 2,9 GB) tardó
17 s con segmentos en serie; localizar los keyframes cercanos a un punto, 0,13 s; leer
los de todo el archivo, 5 s. Por eso solo se consultan alrededor de cada corte. NVENC
recodificó 60 s de 720p en 4,9 s. Son datos de un vídeo sintético y con otros procesos en
marcha: sirven de orden de magnitud, no de objetivo exacto.

### 4.3 Contrato compartido

V1 lo implementa y V2, V3, V4 y V5 lo consumen. Si hay que cambiarlo, lo decide el
coordinador y avisa a las tareas afectadas.

```rust
pub struct KeepRange { pub start_ms: u64, pub end_ms: u64, pub name: Option<String> }
pub enum CutOutput { Joined, Separate }
pub enum CutPrecision {
    Keyframe,                              // -c copy
    Exact { video: Box<VideoSettings> },   // recodifica; permite cortar y comprimir a la vez
}
pub enum CutDestination {
    Sibling,                               // junto al original, nombre libre
    Folder { path: String },
    ReplaceOriginal { confirmed: bool },   // solo con Joined
}
pub struct CutRequest {
    pub source: String,
    pub keep: Vec<KeepRange>,              // siempre lo que se CONSERVA, en orden y sin solapes
    pub output: CutOutput,
    pub precision: CutPrecision,
    pub destination: CutDestination,
}
pub struct MediaProbe {
    pub duration_ms: u64, pub width: u32, pub height: u32, pub fps: f64,
    pub video_codec: String, pub audio_codec: Option<String>,
    pub rotation: i32, pub size_bytes: u64, pub captured_at: Option<String>,
}
// probe_media(path) -> MediaProbe
// keyframe_before(path, at_ms) -> u64
```

## 5. Tareas

Tamaño: S (un componente), M (varios archivos), L (varias capas).

### Fase F: cimientos

#### F1. Entorno aislado y pruebas de la app real (M)
**Estado: integrada en `a2f0431`.** CDP es viable y `WEBVIEW2_USER_DATA_FOLDER` surte efecto. Uso:
`pnpm test:e2e [filtro]`, `QMO_E2E_EXE`, `pnpm fixtures [--long]`; ayudas en
`e2e/app.mjs`. La caché aislada va en `QMO_DATA_DIR/cache`. En macOS y Linux la variable no
aísla el perfil del webview. La e2e no está en CI.

Depende de: nada. Resuelve: H30.

- `QMO_DATA_DIR` redirige datos y caché. Todo el código obtiene esas rutas de un único
  módulo `app_paths`, también `lib.rs`, `commands.rs`, el lote y los logs.
- `pnpm dev` acepta `QMO_DEV_PORT` y lo aplica a Vite y a `devUrl`. Sin la variable, todo
  sigue igual.
- `scripts/make-fixtures.mjs` genera en una carpeta temporal: un álbum con cientos de
  imágenes, vídeos cortos con keyframes separados 10 s, un `.mkv`, un vídeo sin audio, uno
  rotado, uno HEVC, y con `--long` uno de 2 h.
- Prueba e2e que abre el binario real en Windows y lo maneja con Playwright por CDP
  (`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=<puerto>`), con carpeta de
  datos de WebView2 propia. Hay que comprobar que `WEBVIEW2_USER_DATA_FOLDER` surte efecto.
  Si CDP no es viable, documentar la alternativa probada.

Aceptación:
- [x] Dos instancias a la vez, con puertos y datos distintos, no se afectan.
- [x] Tras la e2e, el `settings.json` real no ha cambiado (comparar hash).
- [x] `pnpm test:e2e` abre un álbum de prueba y renombra un archivo.

#### F2. Dividir el frontend (L)
**Estado: integrada en `2a78914`.** Estado en `src/lib/state`, vistas en `src/lib/views`, atajos en
`src/lib/keyboard`, estilos en `src/lib/styles` (el orden de importación importa). La vista
`editor` está declarada y sin montar (V4). Sin verificar en la app nativa (F1).

Depende de: nada. Resuelve: H29. Sin cambios visibles.

- `+page.svelte` queda como contenedor: decide la vista (`home`, `workspace`, `editor`) y
  monta diálogos globales. El estado pasa a módulos `.svelte.ts` por área: workspace,
  preferencias, trabajos y avisos.
- El teclado pasa a un registro de atajos por contexto, con tests, en lugar de una cadena
  de `if`.
- `app.css` conserva variables y estilos base. El resto va a `src/lib/styles/<área>.css` o
  al componente. Se eliminan las reglas duplicadas, como `.modal-backdrop`.
- `i18n.ts` se divide en `src/lib/i18n/<área>.ts` con la misma API. Un test comprueba que
  `en` y `es` tienen las mismas claves.

Aceptación:
- [x] Las capturas de `pnpm capture-screenshots` antes y después son equivalentes.
- [x] Ningún archivo nuevo supera 400 líneas y `+page.svelte` baja de 300.

#### F3. Dividir el backend y sacar trabajo del hilo principal (L)
**Estado: integrada en `35f7b4e`.** `capabilities.json` y su clave en `capabilities.rs`; el recorte vive
en `trim.rs`, fuera del mutex. Sin verificar: primera imagen con un lote interrumpido real (U2).

Depende de: nada. Resuelve: H5, H6.

- `commands.rs` pasa a `commands/{workspace,organize,video,batch,settings,system}.rs`. El
  registro de comandos en `lib.rs` queda agrupado por módulo.
- Todo comando que toque disco o lance procesos es asíncrono con `spawn_blocking`. Ningún
  proceso ffmpeg corre con el mutex de `AppState` tomado.
- Las capacidades de ffmpeg se detectan solo cuando alguien las necesita, en paralelo por
  fabricante y con el resultado en `capabilities.json`. La clave incluye ruta, tamaño,
  fecha y versión de ffmpeg. Hay un botón "Volver a detectar".
- `resume_interrupted_batch_job` no retrasa la primera imagen de la ventana.

Aceptación:
- [x] Un test prueba que otro comando responde mientras corre una operación lenta.
- [x] Un arranque normal no lanza ninguna codificación de prueba.
- [x] Los nombres de comandos y sus respuestas no cambian.

### Fase S: workspaces y almacenamiento

#### S1. Almacenamiento central y registro de workspaces (L)
**Estado: integrada en `8fa4ac5`.** Tres pasadas de revisión independiente. `undo.rs` es el único camino
para deshacer y `fs_util::rename_new` el único movimiento sin reemplazar. `list_workspaces` mira los discos (hasta
1,5 s); `get_bootstrap` no. Los checkpoints siguen en `batch-jobs/`, y las copias en `trim-backups/` y `batch-backups/`
(S3). Un lote interrumpido puede dejar `.qmo-replacing-*`, que quizá sea el único original: nunca se borra solo. Sin
verificar: FAT, red, dos discos reales, macOS, Linux y corte de luz.

Depende de: F1, F3. Resuelve: H3, H4, H7, H9, H10, H11, H12.

- Módulo `storage` con el árbol de 4.1, `schema_version`, escritura atómica y copia
  `.corrupt` para cualquier JSON ilegible, con aviso al usuario.
- `workspaces.json`: identificador estable, ruta, nombre editable, última apertura, fijado
  y resumen (total, pendientes, estadísticas).
- La sesión guarda rutas relativas a la raíz. "Localizar carpeta…" solo cambia la raíz.
- Abrir es atómico: se prepara el estado nuevo aparte y se sustituye al final. Si falla, el
  workspace abierto queda intacto en memoria y en disco.
- Una carpeta sin elementos pendientes se abre como terminada, no como error. Una que no
  existe devuelve "no disponible".
- Migración desde `.quick-media-organizer/session.json` y `.quick-photo-organizer/`:
  importar, verificar releyendo y solo entonces borrar el JSON antiguo. Las copias que
  todavía usa el historial no se mueven. Si se interrumpe, se puede repetir.
- `last_folder_path` y las carpetas con sesión conocida alimentan el registro la primera vez.
- Guardado agrupado (unos 300 ms) para saltar; inmediato para acciones que mueven archivos,
  y siempre al cerrar. Un fallo al guardar se muestra.
- Comandos: `get_bootstrap`, `list_workspaces`, `open_workspace`, `add_workspace`,
  `update_workspace`, `remove_workspace`, `relocate_workspace`, `close_workspace`.
- `remove_workspace` quita la entrada y su sesión. Nunca borra media.

Aceptación:
- [x] Test de H4: abrir una carpeta vacía o inexistente conserva el historial de la anterior.
- [x] Test de migración con una sesión real de 0.2.0 y con una de `.quick-photo-organizer`.
- [x] Test de deshacer tras mover el álbum y relocalizarlo.
- [x] Abrir y organizar sin borrar ni reemplazar no crea nada dentro del álbum.

#### S2. Splash, Inicio y primera ejecución (L)
**Estado: integrada en `669f140`.** 369 pruebas de Rust, 276 de frontend, 12 de la línea de tiempo y 43 e2e, tres de ellas con sustitutos de PowerShell (ver V6). La app abre siempre en Inicio y el arranque no enseña las reglas si hay carpetas (la e2e mira cada frame). Queda cerca de 1 s de fondo oscuro liso mientras carga WebView2: el logo no puede salir antes. Soltar carpetas está probado con el evento de Tauri, no arrastrando desde el explorador. La captura de bienvenida de la web y `docs/screenshots` es la antigua: queda para U2. Sin verificar: macOS y Linux.

Depende de: F2, S1. Resuelve: H1, H2, H3.

- Splash en `app.html` con HTML y CSS en línea: logo y spinner desde la primera imagen, con
  el color de fondo fijado también en `tauri.conf.json` para que no haya un destello blanco.
  Se retira cuando responde `get_bootstrap`. Sin duración mínima artificial. Respeta
  `prefers-reduced-motion`. A los 10 s ofrece reintentar y ver el registro.
- Nada se dibuja antes de tener el bootstrap: ni reglas ni pantalla vacía.
- Inicio: lista de workspaces con miniatura, nombre, ruta, última apertura y progreso.
  Acciones: abrir, añadir carpeta, fijar, renombrar, mostrar en el explorador, localizar y
  quitar de la lista. Con muchos, buscador.
- Se puede soltar una carpeta sobre Inicio para añadirla.
- Estados: sin workspaces, carpeta no disponible, terminada, cargando y trabajo interrumpido.
- Las reglas salen una única vez, solo si no hay workspaces ni se vieron antes. Cualquier
  forma de cerrarlas cuenta. Después están en Ayuda.
- Desde un workspace siempre hay una vuelta visible a Inicio.
- Teclado completo: flechas, `Enter`, `Supr` para quitar con confirmación.

Aceptación:
- [x] Una e2e graba el arranque con workspaces y comprueba que las reglas no aparecen en
      ningún momento.
- [x] Diez arranques seguidos terminan en Inicio.
- [x] Desconectar la carpeta muestra "no disponible" y ofrece localizarla.

#### S3. Copias y espacio en disco (M)
**Estado: integrada en `e84853a`.** 472 pruebas de Rust, 411 de frontend, 12 de la línea de tiempo y 69 e2e, tres de ellas con sustitutos de PowerShell (ver V6); otras 2 solo hacen capturas y se omiten. La revisión la hizo un worker que no escribió el código: encontró 6 fallos con pruebas (tres podían dejar borrar una copia necesaria o perder un deshacer), todos corregidos. Una prueba cierra la app en cada momento de un reemplazo e intenta borrarlo todo: el original siempre se recupera. Sin verificar: dos ordenadores reales con el mismo disco, carpeta de red, discos extraíbles, FAT/exFAT, macOS y Linux.

Depende de: S1, V1. Resuelve: H8.

- Al caducar una entrada del historial, su copia queda huérfana. Se listan las huérfanas y se
  borran solo cuando el usuario lo pide, con el tamaño a la vista.
- Panel "Almacenamiento" en Opciones: qué guarda la app, dónde, cuánto ocupa, abrir carpeta,
  vaciar caché y borrar copias. Avisa de que borrar copias impide deshacer.
- La carpeta oculta lleva el atributo de oculta en Windows y se borra al quedar vacía.
- Al arrancar se retiran temporales propios abandonados (`.trim-tmp-`, `.qmo-tmp-`). Los
  `.qmo-replacing-` y `.qmo-undo-` pueden ser la única copia de un original: se ofrecen para
  recuperar y no se borran solos.

Aceptación:
- [x] Un test demuestra que nunca se borra una copia citada por el historial.
- [x] Un test simula un cierre a mitad de reemplazo y recupera el original.

### Fase V: vídeo

#### V1. Motor de corte (L)
**Estado: integrada en `1a18089` y `d1f634e` (remates).** Vídeo sintético de 2 h (4482 MB, resultado 3247 MB, quitando tres
partes): corte 15,7 / 19,2 / 16,4 s; copia en disco 10,0 / 6,8 / 9,8 s; mediana 1,68 veces. Contra una copia
ya en caché (3,4 a 4,7 s) supera el triple. Antes el desfase era de 6 s; ahora, menos de 0,1 s. Las copias siguen en
`trim-backups/`. Cada reemplazo deja una nota `<copia>.trim.json` hasta que el deshacer está guardado: S3 la
lee con `TrimNote::stage_on_disk`. Sin verificar: disco lleno real, macOS, Linux y grabaciones de cámaras reales.

Depende de: F3. Resuelve: H13, H14, H15, H20.

- Módulo `cut/` con partes puras (normalizar rangos, complemento, plan, argumentos) y
  ejecución separada, siguiendo 4.2 y 4.3.
- Antes de empezar: espacio libre suficiente para segmentos y resultado, y rangos válidos.
  Los segmentos temporales van en el volumen de destino.
- Conserva todas las pistas de audio, subtítulos compatibles, rotación, metadatos y fechas.
  Las pistas de datos que el contenedor no admite se descartan con aviso, sin fallar.
- `Exact` recodifica con los ajustes y las alternativas GPU, CPU y AAC de `video_backend`.
- Verificación antes de publicar el resultado: duración esperada con tolerancia de un
  keyframe por unión, inicio de audio y vídeo alineado, y decodificación de una ventana
  alrededor de cada unión. Si la copia rápida no la pasa, ofrece el modo exacto. No publica
  un archivo dudoso.
- `trim_current_video` pasa a usar este motor. Para reemplazar, el original se renombra a la
  carpeta de copias, sin copiarlo, y el deshacer sigue funcionando.
- Añade `.mts`, `.m2ts`, `.ts`, `.webm` y `.mpg`, con salida a un contenedor compatible.

Aceptación:
- [x] Un test falla con el `trim_lossless` actual y pasa con el nuevo: desfase entre audio y
      vídeo menor de 100 ms en un corte lejos de un keyframe.
- [x] Tests reales con ffmpeg: 2 y 5 rangos, H.264 con B-frames, HEVC, sin audio, dos
      audios, rotado, `.mkv` y `.mts`.
- [x] Cancelar o fallar no deja temporales y el original conserva su hash.
- [x] Con el vídeo de 2 h, quitar tres partes en modo rápido tarda como mucho el triple que
      copiar el resultado en ese disco. Se anotan ambos tiempos.

#### V2. Cola de trabajos única (L)
**Estado: integrada en `4b0583d`.** 420 pruebas de Rust, 290 de frontend, 12 de la línea de tiempo y 48 e2e, tres de ellas con sustitutos de PowerShell (ver V6). Los trabajos van a una cola, solo bloquean sus archivos y continúan tras cerrar la app. Se conserva la posición aunque una conversión cambie el nombre, y el álbum solo se vuelve a leer si se escribió algo en él. Guardar el estado cuesta unos 23 ms con 500 archivos y 190 ms con 5.000 (compilación de depuración). La segunda revisión no fue independiente: ver la decisión 36. Sin verificar: un disco extraíble o de red real, un corte de luz, macOS y Linux.

Depende de: V1. Resuelve: H19, D6.

- El runner del lote se generaliza a trabajos `Convert` y `Cut`, con cola. Se conservan
  checkpoints, reanudación, límite de una codificación GPU y registro de deshacer.
- Un checkpoint en curso de 0.2.0 se sigue pudiendo leer.
- Solo se bloquean los archivos que usa un trabajo. El resto se puede organizar mientras
  tanto. Tocar uno en uso devuelve un mensaje claro.
- Un corte interrumpido vuelve a empezar desde el principio, limpiando sus temporales.
- Cada trabajo informa de porcentaje, velocidad y tiempo restante.
- Al terminar, los archivos nuevos entran en la cola del workspace sin perder la posición.

Aceptación:
- [x] Test: renombrar otro archivo funciona durante un trabajo; el que está en uso se rechaza.
- [x] Test: dos trabajos se ejecutan en orden y cancelar uno no afecta al otro.
- [x] Los tests del lote siguen pasando.

#### V3. Línea de tiempo (L)
**Estado: integrada en `7c4c4c0`.** Lógica en `src/lib/editor/`, componente en `src/lib/components/timeline/`,
demostración en `/timeline-demo` (solo desarrollo) y `pnpm test:timeline`. 60 fps con 2 h y 50
partes; 55,5 con otra compilación en marcha. Sin verificar: app nativa (V4), lector de pantalla y
vídeos de fps variable (se supone fps constante).

Depende de: F2. Resuelve: H18.

- Lógica pura en `src/lib/editor/`, con tests: segmentos, dividir, borrar, unir, ajustar
  bordes sin solapes, complemento, deshacer y rehacer, y conversión de tiempo a píxeles.
- Componente `Timeline`: segmentos con tiradores arrastrables, cursor, regla en `h:mm:ss`,
  zoom con rueda centrado en el puntero, desplazamiento, minimapa y ajuste magnético a
  cursor, bordes y keyframe. Mientras se arrastra, el vídeo muestra ese fotograma.
- Precisión de un fotograma en un vídeo de 2 h, combinando zoom, campo de tiempo editable y
  teclas.
- Teclado: espacio, `J` `K` `L`, flechas (fotograma), `Mayús`+flechas (1 s), `I` `O` para
  entrada y salida, `S` para dividir, `Supr` para quitar, Ctrl+Z y Ctrl+Mayús+Z.
- Accesible: tiradores enfocables, con nombre y valor, y ajustables con flechas.
- Se desarrolla con datos de demostración, sin depender del backend.

Aceptación:
- [x] Tests de la lógica, incluidos bordes, rangos mínimos y 50 segmentos.
- [x] Prueba de Playwright con arrastre, zoom, división y deshacer.
- [x] Arrastrar en un vídeo de 2 h con 50 segmentos no baja de 50 fps.

#### V4. Editor: quitar partes (L)
**Estado: integrada en `8db63b6`.** 430 pruebas de Rust, 315 de frontend, 12 de la línea de tiempo y 58 e2e, tres de ellas con sustitutos de PowerShell (ver V6). Con un vídeo sintético de 2 h, quitar tres partes (automatizado) tarda 0,16 s y exportar 863 MB, 5,0 s (4,4–6,5 s). «Ver resultado» enseña lo quitado 59 ms como mucho. La entrada desde la cuadrícula la pone O2. Se corrigió en la revisión que el diálogo indicaba una carpeta equivocada para la copia del original, también en el lote. Si el disco no deja mover el original a la carpeta del álbum, la copia se queda junto al vídeo y el diálogo no puede saberlo antes. Sin verificar: HEVC sin extensión y fps variable dentro del editor, los diálogos nativos de elegir archivo, vídeos de cámara reales y macOS.

Depende de: S1, V1, V2, V3. Resuelve: D3, D4.

- Vista de editor a pantalla completa, desde el workspace (`E`), la cuadrícula o Inicio con
  "Editar un vídeo…" sin crear un workspace.
- Flujo del partido en pocos pasos: ir al inicio, marcar, ir al final, quitar; repetir.
  Lo quitado queda atenuado y se puede recuperar con un clic.
- Lista de partes con inicio, fin y duración editables, y resumen: duración original, final,
  tamaño estimado y número de partes.
- "Ver resultado" reproduce saltando lo quitado, sin exportar.
- En modo rápido se marca el punto real del keyframe y la diferencia, por ejemplo
  "empieza 1,8 s antes".
- Exportar: nombre, destino, rápido o exacto, y opción de comprimir a la vez con los presets
  del lote. Reemplazar el original pide confirmación.
- La edición sin exportar se guarda sola y se recupera al volver. Si el archivo cambió, se
  avisa.
- El recorte simple del panel lateral sigue disponible para ajustes rápidos y ofrece "Abrir
  en el editor".

Aceptación:
- [x] E2E con el vídeo largo: quitar tres partes, exportar y comprobar duración, sincronía y
      hash intacto del original.
- [x] Cerrar la app a mitad de edición y recuperarla.
- [x] "Ver resultado" no enseña ningún fragmento quitado más de 150 ms.

#### V5. Editor: varios clips (M)
**Estado: integrada en `569eece`.** 444 pruebas de Rust, 406 de frontend, 12 de la línea de tiempo y 66 e2e, tres de ellas con sustitutos de PowerShell (ver V6); otras 2 solo hacen capturas y se omiten. `CutRequest` gana `any_order` para clips reordenados o solapados; sin ella, la regla de 4.3 no cambia. Límites: tras reiniciar la app no se ofrece reintentar los clips fallidos, y hay que exportarlos otra vez; al unir en rápido, cada tramo puede traer hasta unos 0,2 s de más, así que los siguientes entran algo más tarde (el sonido sigue sincronizado, y con el corte exacto no pasa por esa causa). Sin verificar: vídeos de cámara reales.

Depende de: V4.

- Modo "Sacar clips" sobre la misma línea de tiempo. Aquí los rangos pueden solaparse, así
  que se guardan como lista propia y se exportan uno a uno con el motor de V1.
- Crear con entrada y salida, o arrastrando en la línea de tiempo. Duplicar, reordenar,
  renombrar y reproducir cada clip.
- Nombre automático `<vídeo>_01`, plantilla editable y sin sobrescribir nunca.
- Exportar todos, los seleccionados, o unirlos en un único resumen en el orden de la lista.
- Progreso por clip. Si uno falla, los demás terminan y se puede reintentar.

Aceptación:
- [x] E2E: cinco clips con dos solapados, nombres y duraciones correctos.
- [x] E2E: unir tres clips en un orden distinto al original.

El orden de `keep` en 4.3 es ascendente para quitar partes. Para unir clips reordenados o
solapados, V5 amplía el contrato con una bandera explícita y sus tests.

#### V6. Previsualización de vídeos largos (L)
**Estado: integrada en `3ac088f`.** 368 pruebas de Rust, 244 de frontend, 12 de la línea de tiempo y 26 e2e. Tres e2e usan PowerShell, que se colgó en todo el equipo al caer Microsoft Defender (evento 5008); se pasaron con copias temporales que bloquean el archivo con Python y leen el título con `tasklist`, sin cambiar lo que comprueban. En el vídeo de 2 h en H.264: primera imagen en 739-891 ms (antes 712-1037, sin mejora) y tira en 2,6-3,0 s. En HEVC sin decodificador, una de cinco primeras imágenes pasó de 1 s (1103 ms); con el equipo saturado no se cumplen los tiempos. HEVC sin la extensión solo está simulado: este equipo la tiene. La tira y la onda se conectan en V4. Sin verificar: macOS, Linux, GPU que no sea NVIDIA, vídeos reales, disco lleno.

Depende de: F3, S1. Resuelve: H16, H17.

- Orden de intentos: original, cambio de contenedor y versión ligera a 540p. El paso al
  siguiente es automático si WebView2 no reproduce el anterior.
- La versión ligera se genera en segundo plano con progreso, cancelación y GPU si existe.
  Se empieza a ver antes de terminar si es viable; si no, se explica la espera.
- La limpieza de caché nunca borra lo que está en uso ni lo recién creado. El límite es
  configurable y se comprueba el espacio libre.
- Tira de fotogramas para la línea de tiempo: unas 40 miniaturas con búsqueda rápida, poca
  concurrencia y cancelación al cambiar de vídeo.
- Forma de onda bajo demanda, en segundo plano y guardada en caché.

Aceptación:
- [x] Test de H16: un archivo mayor que el límite sigue existiendo tras la limpieza.
- [x] En el vídeo de 2 h, la primera imagen sale en menos de 1 s y la tira en menos de 10 s.
- [x] Un HEVC se ve en una máquina sin la extensión. Si no se puede probar, se dice.

### Fase O: organización

#### O1. Miniaturas y metadatos (L)
**Estado: integrada en `d6f35a7`.** 340 pruebas de Rust y 232 de frontend en verde al integrar. La e2e dio 16 de 17 por una carrera anterior a O1: el arranque quitaba el foco a un diálogo abierto y podía cambiar la carpeta recién abierta por la última. Arreglado en `1ca02f2`, con 20 de 20. 5.000 archivos, del clic a la primera foto (mediana, builds debug, disco caliente): primera apertura de 1184 a 604 ms, con ruido (421-1406); segunda, de 1147 a 271 ms. Un solo recorrido por apertura, contado en `opening_tests.rs`. El scroll horizontal del lote a 900×600 ya existía y queda para U1. Sin verificar: disco frío o de red, build release, macOS, Linux y HEIC de un iPhone real.

Depende de: F1, F3. Resuelve: H25, H26, H27, H28.

- Servicio de miniaturas en `app_cache_dir`, con clave de ruta, tamaño y fecha. Prioriza lo
  visible, cancela lo que deja de verse y limita la concurrencia.
- Imágenes, HEIC y vídeos. Respeta la orientación EXIF.
- Confirmar H28 en Windows. Si se cumple, la vista grande usa un JPEG en caché.
- Fecha de captura, duración y dimensiones de los vídeos, leídas en segundo plano.
- Un único recorrido del árbol por apertura, sin entrar en carpetas ignoradas.

Aceptación:
- [x] Un test cuenta un solo recorrido por apertura.
- [x] Con 5.000 archivos se ve la primera pantalla sin esperar a todos los metadatos. Se
      anotan tiempos antes y después.

#### O2. Cuadrícula de exploración (L)
**Estado: integrada en `4f7d5d2`.** 431 pruebas de Rust, 381 de frontend, 12 de la línea de tiempo y 62 e2e, tres de ellas con sustitutos de PowerShell (ver V6); otras 2 solo hacen capturas y se omiten. Con 5.000 archivos en compilación de depuración: 63 miniaturas como máximo y 58,8 fps a 900×600; 180 y 60,1 fps a 1920×1080. El orden y el tamaño de miniatura se recuerdan; los filtros, no. Las acciones en grupo son de O3. Un aviso puede tapar un momento los filtros a 900×600: queda para U1. Sin verificar: un álbum real, Live Photos reales, lector de pantalla y macOS.

Depende de: F2, S1, O1. Resuelve: H24.

- Cambio entre Revisar (uno a uno, como hoy) y Cuadrícula con `G`, conservando posición.
- Cuadrícula virtualizada con tamaño de miniatura ajustable.
- Filtros: fotos, vídeos, Live Photos, pendientes y procesados. Búsqueda por nombre.
- Orden por captura, nombre, modificación, tamaño y duración, ascendente o descendente.
  Los nombres se ordenan de forma natural: `IMG_2` antes que `IMG_10`.
- Separadores por día al ordenar por fecha.
- Selección con clic, Ctrl, Mayús, recuadro y teclado. `Enter` abre en Revisar.
- El lote reutiliza esta cuadrícula y se elimina `BatchSelectGrid`.

Aceptación:
- [x] Con 5.000 elementos, menos de 300 miniaturas en el DOM y desplazamiento a 50 fps o más.
- [x] Filtrar u ordenar no cambia qué archivo recibe una acción. Hay un test.

#### O3. Acciones en bloque y arrastre (L)
**Estado: integrada en `8f87ca2`.** 508 pruebas de Rust, 430 de frontend, 12 de la línea de tiempo y 73 e2e, tres de ellas con sustitutos de PowerShell (ver V6); 5 se omiten: 4 solo hacen capturas y otra necesita un segundo disco. Una prueba cierra la app en cada cambio de disco de mover, borrar, renombrar en cadena, pasar a otro disco y deshacer, y otra vez durante la recuperación: todo queda como antes o como después. Medido por el worker: 1.500 archivos sin bloquear la ventana (fotograma más lento, 100 ms) y un vídeo grande de `C:` a `D:`, que se cancela en 0,2–1,9 s. Sin revisor independiente (decisión 63). Sin verificar: macOS, Linux, FAT, disco lleno y falta de permisos reales, y lector de pantalla.

Depende de: O2. Resuelve: D3.

- Panel de carpetas con árbol, favoritas y recientes. Se arrastra la selección a una carpeta.
- Mover, borrar y renombrar en bloque con contador, con vista previa de los nombres.
- Un bloque es una sola entrada de deshacer. Si falla a la mitad, se revierte entero.
- Enviar la selección a optimizar o un vídeo al editor.
- Las parejas de Live Photo nunca se separan.
- Teclas `1` a `9` para mover a las carpetas favoritas cuando no se escribe.

Aceptación:
- [x] Test: mover 200 archivos y deshacer deja nombres, rutas y fechas idénticos.
- [x] Test: un fallo en el archivo 50 deja todo como estaba.
- [x] Prueba de arrastre con Playwright y alternativa completa por teclado.

#### O4. Flujo de teclado al revisar (S)
**Estado: integrada en `4e101b1`.** Ayuda, barra y `keyboard.mdx` salen de `keyboard/reference.ts`, con un
test que las compara. Sin verificar: AltGr y Alt+[ con pulsaciones físicas en teclado español, y Mac.

Depende de: F2, F3. Resuelve: H21, H22, H23.

- La carpeta destino sigue activa hasta `Esc` o cambiarla, también al saltar.
- `Supr` manda a `_deleted/` cuando no se está escribiendo.
- `[` y `]` funcionan con el foco en el vídeo. En el campo de nombre se escriben como texto,
  así que se añaden `Alt+[` y `Alt+]`, válidos en cualquier foco. Comprobar teclado español.
- Dos pulsaciones rápidas de flecha no pueden dejar en pantalla un archivo distinto del que
  tiene activo el backend.

Aceptación:
- [x] Tests de Rust para la carpeta persistente y del registro de atajos para lo demás.
- [x] La ayuda, la barra de atajos y `gh-pages/content/docs/keyboard.mdx` coinciden.

### Fase U: acabado

#### U1. Interfaz de trabajos y coherencia visual (L)
**Estado: integrada en `64a5815`.** 509 pruebas de Rust, 450 de frontend, 12 de la línea de tiempo y 85 e2e, tres de ellas con sustitutos de PowerShell (ver V6); 5 se omiten: 4 solo hacen capturas y otra necesita un segundo disco. Rechazada una vez: el diálogo de reemplazar originales enseñaba el nombre interno de un texto, y su permiso valía para archivos añadidos después. Ahora una prueba comprueba que existe cada texto usado. Capturas de 42 estados en dos idiomas y dos tamaños; axe sin errores graves, salvo el tamaño mínimo de los tiradores de la línea de tiempo, exento porque sus tiempos se escriben en campos. Sin verificar: lector de pantalla real, alto contraste de Windows, macOS y Linux.

Depende de: V4, O2.

- Indicador global de trabajos, visible en cualquier vista, con detalle, cancelar, reintentar
  y abrir resultado.
- El lote deja de ser un diálogo de tres pasos que bloquea: misma selección, ajustes y cola.
- Un sistema común de botones, diálogos, avisos y estados vacíos. Los errores permanecen
  hasta cerrarlos y dicen qué hacer.
- La barra de atajos muestra solo lo útil en el contexto y se puede plegar.
- Accesibilidad: foco atrapado y devuelto en diálogos, contraste AA, foco visible y
  movimiento reducido.
- Se mantiene la identidad oscura y sobria actual. No es un rediseño de marca.

Aceptación:
- [x] Capturas de todas las vistas y estados en `en` y `es`, sin texto cortado a 900×600.
- [x] axe sin errores graves en Inicio, Revisar, Cuadrícula, Editor y Lote.

#### U2. Documentación y verificación final (M)
**Estado: integrada en `c9c3ade`.** 509 pruebas de Rust, 451 de frontend, 12 de la línea de tiempo y 85 e2e, tres de ellas con sustitutos de PowerShell (ver V6); 5 se omiten: 4 solo hacen capturas y otra necesita un segundo disco. Con el binario de release de `main` repetí el editor, los clips, los trabajos y las acciones en grupo: 22 pasan y una falló porque la app movía 1.500 archivos antes de que llegase la cancelación; con 5.000 pasa en release y en debug. `pnpm tauri build --no-bundle` y `pnpm smoke:startup` pasan sobre `main`, y `origin/main` sigue en `b2a40d7`. El recorrido con el binario de release lo hizo el worker, con datos generados: primera ejecución, migración desde 0.2.0, partido de 2 h, cinco clips, 5.000 fotos y lote cerrado a mitad. El partido, los clips y las fotos se probaron con un binario anterior de la misma rama; después cambiaron solo pruebas, documentación y capturas. Sin verificar: macOS y Linux, instalador y actualizador, archivos reales de cámara o iPhone, discos de red, extraíbles, FAT o llenos, corte de luz, GPU que no sea NVIDIA y lector de pantalla.

Depende de: todas.

- README en ambos idiomas, `gh-pages/content/docs`, capturas y `CHANGELOG.md`. `safety.mdx`
  describe el árbol real de 4.1.
- Recorrido completo con el binario de release: primera ejecución, migración desde 0.2.0,
  partido de 2 h, cinco clips, 5.000 fotos y lote con cierre a mitad.
- Tabla de tiempos antes y después.
- Informe final con lo no verificado, en particular macOS y Linux.

Aceptación:
- [x] Todas las comprobaciones en verde sobre `main`, y `pnpm tauri build --no-bundle` con
      `pnpm smoke:startup`.
- [x] `git rev-parse origin/main` sigue siendo `b2a40d7`.

## 6. Orden

| Oleada | Tareas en paralelo | Motivo |
|---|---|---|
| 1 | F1, F2, F3 | Cimientos. F1 y F3 tocan `lib.rs`: se integra antes F3 y F1 se actualiza |
| 2 | S1, V1, V3, O4 | Áreas separadas |
| 3 | S2, V2, V6, O1 | S1 y V1 ya integradas |
| 4 | V4, O2, S3 | |
| 5 | V5, O3 | |
| 6 | U1 | Toca todas las vistas |
| 7 | U2 | |

Camino crítico: F3, V1, V2, V4, V5, U1, U2. Si hay que recortar, lo último en entrar es la
forma de onda (V6), los atajos `1` a `9` (O3) y la unión de clips reordenados (V5).

## 7. Riesgos

| Riesgo | Qué hacer |
|---|---|
| La migración pierde historial | Revisión independiente de S1, prueba con sesiones 0.2.0 y borrar solo tras verificar |
| La copia rápida falla con cámaras concretas | Verificar cada resultado y ofrecer modo exacto |
| Conflictos entre ramas | F2 y F3 antes que nada; una sola integración cada vez |
| Disco lleno | `target/` ocupa 4,6 GB por worktree y quedan unos 66 GB en C: y D:. Máximo 4 worktrees vivos y borrar los integrados |
| Solo se prueba en Windows | Decirlo en el informe. El código específico lleva `cfg` y tests puros |

## 8. Fuera de alcance

Transiciones, títulos, varias pistas, música, detección automática de jugadas, sincronización
en la nube, publicación de versiones y cualquier push.

## 9. Skills

El proyecto no trae skills propias. Todas las de aquí son globales, del plugin de Svelte o de
Claude Code, salvo las marcadas con †, que hay que instalar. Si una no está disponible, se sigue
sin ella y se dice en el informe. Cada worker carga solo las de su tarea.

### Por tarea

| Tarea | Skills |
|---|---|
| Coordinador | `orchestration`, `orca-cli`, `code-review` |
| F1 | `playwright-best-practices`, `rust-best-practices`†, `tauri-v2`† |
| F2 | `svelte-core-bestpractices`, `svelte:svelte-code-writer`, `codebase-design`, `vitest`† |
| F3 | `codebase-design`, `rust-best-practices`†, `tauri-v2`† |
| S1 | `tdd`, `codebase-design`, `rust-best-practices`† |
| S2 | `svelte-core-bestpractices`, `svelte:svelte-code-writer`, `frontend-design`, `playwright-best-practices`, `accessibility`†, `tauri-v2`† |
| S3 | `tdd`, `rust-best-practices`†, `svelte-core-bestpractices` |
| V1 | `tdd`, `diagnosing-bugs`, `codebase-design`, `rust-best-practices`† |
| V2 | `tdd`, `codebase-design`, `rust-best-practices`†, `tauri-v2`† |
| V3 | `prototype` (solo la interacción), `tdd`, `svelte-core-bestpractices`, `svelte:svelte-code-writer`, `accessibility`†, `vitest`† |
| V4, V5 | `svelte-core-bestpractices`, `svelte:svelte-code-writer`, `frontend-design`, `playwright-best-practices`, `tdd` |
| V6 | `diagnosing-bugs`, `rust-best-practices`†, `tauri-v2`† |
| O1 | `diagnosing-bugs`, `tdd`, `rust-best-practices`† |
| O2 | `svelte-core-bestpractices`, `svelte:svelte-code-writer`, `frontend-design`, `playwright-best-practices`, `accessibility`† |
| O3 | `tdd`, `svelte-core-bestpractices`, `playwright-best-practices`, `accessibility`†, `rust-best-practices`† |
| O4 | `tdd`, `svelte-core-bestpractices` |
| U1 | `frontend-design`, `svelte-core-bestpractices`, `svelte:svelte-code-writer`, `playwright-best-practices`, `accessibility`† |
| U2 | `run`, `playwright-best-practices`, `orca-computer-use` |

En cualquier tarea:

- `diagnosing-bugs` ante un fallo que no se entiende o una regresión de rendimiento.
- `resolving-merge-conflicts` al poner la rama al día.
- `orca-computer-use` para lo que CDP no alcanza, como el diálogo nativo de elegir carpeta.
- Todo `.svelte` nuevo o modificado pasa por `svelte-autofixer`, del MCP de Svelte.

### Salvedades

Este backlog manda sobre lo que diga una skill.

- Las que piden consultar o confirmar algo con el usuario se responden con el backlog o con el
  coordinador. En `tdd`, los puntos de prueba acordados son los criterios de aceptación.
- `code-review` pide subagentes y un gestor de incidencias: se omiten ambos.
- `frontend-design` busca una identidad nueva. Aquí se conserva la actual y se usa para
  jerarquía, estados, textos y detalle.
- `prototype` es código para tirar: no se integra en `main`.
- Para ffmpeg manda la sección 4.2. No se usa ninguna skill: la más instalada recomienda
  `-i … -ss … -c copy`, que es el origen de H13.

### No usar

`release-prep` crea tags. `design-taste-frontend` y `hallmark` son para webs públicas.
`anti-ui-slop` depende de un servicio externo. `gpui-kit` es otro framework. `hyperframes*` y
`media-use` generan vídeos, no editores. `windows-desktop-e2e` excluye las apps con WebView2.
