# Quick Media Organizer

**Organiza miles de fotos y vídeos del móvil con el teclado — sin usar el ratón.**

<!-- badges:start -->
[![Documentación](https://img.shields.io/badge/docs-website-d4cfc7?style=flat&labelColor=101014)](https://alexadiaconitei.github.io/quick-media-organizer/)
[![Última versión](https://img.shields.io/github/v/release/AlexAdiaconitei/quick-media-organizer?style=flat&labelColor=101014&color=d4cfc7)](../../releases/latest)
[![CI](https://github.com/AlexAdiaconitei/quick-media-organizer/actions/workflows/ci.yml/badge.svg)](../../actions/workflows/ci.yml)
![Licencia MIT](https://img.shields.io/badge/license-MIT-blue)
![Plataformas](https://img.shields.io/badge/platform-macOS%20%7C%20Windows-lightgrey)
![Tauri](https://img.shields.io/badge/built%20with-Tauri%202-orange)
<!-- badges:end -->

[🇬🇧 Read in English](README.md)

<p align="center">
  <img src="docs/screenshots/welcome.png" alt="Pantalla de bienvenida" width="720" />
</p>

---

## Por qué lo hice

Sinceramente: **lo necesitaba yo**.

Tenía carpetas llenas de backups del móvil — miles de archivos `IMG_1234…` mezclados con vídeos — y ninguna herramienta me convencía: lentas, pesadas o pensadas para otra cosa. No quería una biblioteca de fotos completa. Solo quería **renombrar**, **ordenar en carpetas**, **recortar vídeos** y **seguir** — lo más rápido posible, con las manos en el teclado.

Así que creé **Quick Media Organizer**. No es un pitch de startup; es una herramienta que uso a diario. La comparto en open source porque espero que le sirva a alguien más con el mismo lío.

Si te ahorra tiempo, te agradecería de corazón un [café ☕](https://buymeacoffee.com/ferran_vidal). Me ayuda a seguir mejorándola cuando tengo ratos libres.

---

## Qué hace

- **Renombrar** fotos y vídeos al instante con `Enter`
- **Mover** a subcarpetas como `gym/`, `viajes/portugal/`, `documentos/` con `Ctrl+F`
- **Ver toda la carpeta en una cuadrícula** con `G`: filtrar, ordenar, seleccionar con un
  recuadro o con el teclado, y mover, renombrar con contador o borrar muchos archivos a la vez
- **Recortar vídeos sin pérdida** (FFmpeg, copia de streams) antes de guardar
- **Editar vídeos** con `E`: quitar varias partes, como el descanso de un partido, o sacar
  clips, y exportar rápido sin recodificar o justo donde marcaste, con sonido o sin él
- **Ver cada vídeo** hasta a 2×, saltar 10 segundos y ponerlo a pantalla completa mientras decides
- **Recordar tus carpetas**: Inicio las muestra, cada una con el punto donde la dejaste y
  su propio historial de deshacer, que sigue ahí después de cerrar la app
- **Optimizar en lote** una carpeta entera: reducir vídeos a H.265/H.264/AV1 con la
  resolución que elijas, o convertir fotos a JPEG/WebP/AVIF, en una carpeta nueva
- **Usar la GPU automáticamente** para H.264/H.265/AV1 cuando FFmpeg y el equipo
  admitan NVENC, Quick Sync, AMF, VideoToolbox o VAAPI; si la GPU falla, el
  archivo se reintenta con CPU y el informe guarda el motivo
- **Estimar el tamaño convertido** con muestras reales de tres segundos antes de empezar
- **Seguir organizando mientras se procesa un lote**, y reanudar uno interrumpido al
  volver a abrir la app; solo se reinician los archivos pendientes
- **Eliminar con seguridad** a `_deleted/` dentro de tu carpeta — la app nunca la vacía, y
  `Ctrl+Z` recupera los archivos
- **Saltar**, **navegar** y **deshacer** sin ratón
- **Live Photos** (`.heic` + `.mov`) se mueven, renombran y eliminan juntos
- Se conservan las fechas **EXIF** y los timestamps originales — también al
  convertir en lote: el bloque EXIF se copia al JPEG, PNG o WebP resultante
- **Se actualiza sola** desde las releases de este repositorio, enseñando las
  notas antes de instalar

<p align="center">
  <img src="docs/screenshots/workspace.png" alt="Interfaz con foto y atajos de teclado" width="660" />
</p>

<p align="center">
  <img src="docs/screenshots/grid.png" alt="Cuadrícula con las fotos y los vídeos de una carpeta por días, y el panel de carpetas" width="660" />
</p>

<p align="center">
  <img src="docs/screenshots/workspace-video.png" alt="Interfaz con vídeo y recorte sin pérdida" width="660" />
</p>

<p align="center">
  <img src="docs/screenshots/editor.png" alt="Editor de vídeo con dos partes quitadas en la línea de tiempo" width="660" />
</p>

<p align="center">
  <img src="docs/screenshots/batch-select.png" alt="Optimizar en lote con una carpeta de clips y fotos seleccionada" width="660" />
</p>

<p align="center">
  <img src="docs/screenshots/batch-settings.png" alt="Ajustes del lote: códec, calidad, resolución, audio y salida" width="620" />
</p>

<p align="center">
  <img src="docs/screenshots/batch-done.png" alt="Lote terminado con el espacio ahorrado por archivo" width="660" />
</p>

---

## Descarga

Última versión para tu plataforma:

**[GitHub Releases →](../../releases)**

Windows (`.msi` / `.exe`) · macOS (`.dmg`): de momento la [0.2.0](../../releases/tag/v0.2.0),
porque la 1.0.0 aún no se ha podido probar ahí

### Primer arranque (builds sin firmar)

| SO | Aviso posible | Qué hacer |
|----|---------------|-----------|
| **macOS** | Desarrollador no identificado | Clic derecho → **Abrir** → confirmar una vez |
| **Windows** | SmartScreen | **Más información** → **Ejecutar de todas formas** |

---

## Atajos de teclado

Al revisar un archivo:

| Tecla | Acción |
|-------|--------|
| `Enter` | Renombrar o guardar en carpeta *(también aplica recorte pendiente)* |
| `Ctrl+F` / `⌘F` | Elegir o crear subcarpeta |
| `Ctrl+D` / `⌘D` | Mover a `_deleted/` *(funciona mientras escribes)* |
| `Supr` | Mover a `_deleted/` *(si no hay un nombre escrito)* |
| `⌘⇧Space` / `Ctrl+Space` | Saltar |
| `←` `→` | Anterior / siguiente |
| `Ctrl+Z` / `⌘Z` | Deshacer |
| `Ctrl+M` / `⌘M` | Ver metadata |
| `Ctrl+B` / `⌘B` | Optimizar en lote |
| `Ctrl+O` / `⌘O` | Opciones |
| `?` | Ayuda |
| `[` `]` | Marcar inicio / fin de recorte de vídeo *(`Alt+[` `Alt+]` desde el campo de nombre)* |
| `E` | Abrir el vídeo en el editor *(`Alt+E` desde el campo de nombre)* |
| `G` | Ver toda la carpeta en una cuadrícula, y volver *(`Alt+G` desde el campo de nombre)* |
| `1` a `9` | Mover a esa carpeta favorita *(fuera del campo de nombre)* |
| `Esc` | Cancelar carpeta armada / cerrar modal |

Los que sirven para cada archivo están **en pantalla** al revisar, y la barra se puede
plegar. Inicio, la cuadrícula, el editor y el lote tienen los suyos: pulsa `?` en la app o
mira la [lista completa](https://alexadiaconitei.github.io/quick-media-organizer/docs/keyboard)
(en inglés).

---

## FAQ

**¿Delete borra para siempre?**  
No. Los archivos van a `_deleted/` dentro de tu carpeta. Lo único que la app borra para
siempre son las copias de originales reemplazados, cuando lo pides en **Opciones >
Almacenamiento** y nada las necesita para deshacer.

**¿Hasta dónde llega Deshacer?**  
Cada carpeta guarda sus últimas 100 acciones, también después de cerrar la app. Un lote que
reemplazó originales se puede deshacer si había una carpeta abierta al empezar; si no, los
originales solo están en la carpeta de copias.

**¿Qué escribe la app, y dónde?**  
En tu carpeta, `_deleted/` y las copias de los originales reemplazados. En los datos de la
app, la lista de carpetas, el historial y los cortes sin exportar.
[La lista completa](https://alexadiaconitei.github.io/quick-media-organizer/docs/safety)
(en inglés).

**¿Pierdo la fecha de captura?**  
No. Renombrar y mover no tocan el contenido del archivo. Los vídeos recortados conservan
sus fechas y metadatos. La conversión en lote
sí recodifica, así que el bloque EXIF se copia a mano: funciona con salida
JPEG, PNG y WebP. AVIF no tiene dónde guardarlo, y el panel de ajustes lo
avisa antes de empezar.

**¿Vídeos y Live Photos?**  
Sí. Los vídeos se previsualizan y recortan sin re-codificar. Los pares Live Photo van juntos.

**¿HEIC en Windows?**  
Funciona, también la vista previa. Para mostrar la foto hace falta FFmpeg, que el instalador Standard incluye.

**¿Vídeos que Windows no reproduce, como HEVC?**  
Se ven en una versión ligera hecha con FFmpeg. El original no se toca.

**¿Qué pasa si cierro la app durante un lote?**

La app guarda un checkpoint después de cada archivo terminado. Al volver a
abrir conserva esos resultados, borra la salida temporal incompleta y reanuda
los archivos pendientes. Los cortes sin exportar se guardan según los haces.

**¿Descargo la Standard o la Lite?**  
Cada release publica las dos:

| | Tamaño (instalador Windows) | FFmpeg |
|---|---|---|
| Standard | ~57 MB | incluido, no hay que instalar nada |
| Lite (`-lite`) | ~5 MB | lo instalas tú |

Renombrar y organizar funcionan en ambas. Recortar, editar vídeos y optimizar en lote
necesitan FFmpeg: en la Lite instálalo una vez con
`winget install Gyan.FFmpeg` (Windows), `brew install ffmpeg` (macOS) o
`apt install ffmpeg` (Linux) y vuelve a abrir la app. La copia empaquetada
tiene prioridad sobre la del PATH, porque es la versión con la que se ha
probado.

Para compilar en local: `pnpm build` genera la Lite y `pnpm build:full`
descarga FFmpeg y genera la Standard.

FFmpeg es GPL y sigue siendo un programa aparte, invocado como subproceso; esta
app sigue siendo MIT. El archivo `FFMPEG-LICENSE.txt` viaja con la Standard.

---

### Actualizaciones dentro de la app en un fork

Nada en la app apunta a un repositorio fijo: el endpoint de actualización se
escribe al compilar a partir de `GITHUB_REPOSITORY` (o del remote `origin` si
compilas en local), así que un fork se actualiza desde sus propias releases.

#### Configurar GitHub Actions

Genera una vez el par de claves de firma desde la raíz del repositorio:

```bash
pnpm tauri signer generate -w .tauri/qmo.key
```

Guarda una copia segura de `.tauri/qmo.key` y de su contraseña. No compartas la
clave privada ni la subas al repositorio. Si la pierdes, no podrás publicar
actualizaciones para quienes ya tengan instalada una versión que confíe en esa
clave. El archivo `.tauri/qmo.key.pub` es público y se puede compartir.

En la página del fork en GitHub, abre **Settings > Secrets and variables >
Actions > Secrets**. Pulsa **New repository secret** y crea estos tres secrets
del repositorio:

| Secret | Valor |
|---|---|
| `TAURI_SIGNING_PRIVATE_KEY` | contenido de `.tauri/qmo.key` |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | la contraseña que elijas |
| `TAURI_SIGNING_PUBLIC_KEY` | contenido de `.tauri/qmo.key.pub` |

Consulta la [documentación de secrets de
GitHub](https://docs.github.com/es/actions/how-tos/write-workflows/choose-what-workflows-do/use-secrets)
si no aparece esa sección. Necesitas permisos de escritura sobre el repositorio.

El workflow firma los artefactos, genera `latest.json` y comprueba que contiene
Windows antes de hacer pública la release. Una release sin las dos
claves de firma también se publica, pero no incluye el actualizador. Definir
solo una de las dos claves hace que el workflow falle para evitar una release
mal configurada.

#### Publicar una release

1. Pon la misma versión en `package.json`, `src-tauri/Cargo.toml` y
   `src-tauri/tauri.conf.json`, y ejecuta `cargo check` dentro de `src-tauri`
   para que `Cargo.lock` la siga.
2. Mueve las entradas de `Unreleased` en `CHANGELOG.md` a una sección
   `## [x.y.z] - AAAA-MM-DD`. Las notas de la release salen de esa sección, así
   que si falta o está vacía la release se detiene.
3. Comprueba las dos cosas en local:

   ```bash
   pnpm verify:release 1.0.0
   ```

4. Publícala de cualquiera de las dos formas:
   - **Con tag:** empuja `v1.0.0`.
   - **A mano:** lanza el workflow **Release** desde la pestaña Actions, indica
     la versión y marca **Publish as a prerelease** si hace falta. El workflow
     crea el tag por ti.

Una versión de prelanzamiento como `1.0.1-alpha.1` mantiene la versión base
(`1.0.1`) en los archivos del proyecto y reutiliza esa sección del CHANGELOG; la
aplicación compilada sigue indicando la versión completa. Los prelanzamientos
nunca pasan a ser la release «latest», así que no llegan a quienes usan el
actualizador integrado.

#### Probar una compilación firmada en local

Tauri no lee estas claves desde archivos `.env`. En PowerShell, define las
variables para la sesión actual y construye la versión Standard así:

```powershell
$env:TAURI_SIGNING_PRIVATE_KEY = ".tauri/qmo.key"
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = Read-Host "Contraseña de la clave"
$env:TAURI_SIGNING_PUBLIC_KEY = (Get-Content -Raw .tauri/qmo.key.pub).Trim()
node scripts/updater-config.mjs
pnpm fetch-ffmpeg
pnpm tauri build --config src-tauri/tauri.bundled-ffmpeg.conf.json --config src-tauri/tauri.updater.conf.json
```

Para generar la Lite firmada, omite `pnpm fetch-ffmpeg` y ejecuta:

```powershell
pnpm tauri build --config src-tauri/tauri.updater.conf.json
```

La [documentación del updater de
Tauri](https://v2.tauri.app/plugin/updater/) explica el formato de las claves y
los artefactos firmados.

---

## Compilar

Requisitos: [Node.js](https://nodejs.org/) 22.13+, [Rust](https://rustup.rs/),
[pnpm](https://pnpm.io/) (`corepack enable`)

<!-- clone:start -->
Clónalo y ejecútalo en local:

```bash
git clone https://github.com/AlexAdiaconitei/quick-media-organizer.git
cd quick-media-organizer
pnpm install
pnpm dev
```
<!-- clone:end -->

| Comando | Qué hace |
|---|---|
| `pnpm dev` | Abre la app de escritorio (Tauri + Vite) |
| `pnpm dev:web` | Solo el frontend, en el navegador — sin IPC, casi nada funciona |
| `pnpm check` | Comprobación de Svelte y TypeScript |
| `pnpm build` | Instalador Lite, sin FFmpeg |
| `pnpm build:full` | Descarga FFmpeg y genera el instalador estándar |
| `pnpm fetch-ffmpeg` | Solo descarga FFmpeg en `src-tauri/binaries` |
| `pnpm test:e2e` | Compila la app y maneja la ventana real (solo Windows, necesita FFmpeg) |
| `pnpm fixtures` | Genera un álbum sintético en una carpeta temporal; `--long` añade un vídeo de 2 h |
| `cargo test` (en `src-tauri`) | Tests de Rust; los de FFmpeg se saltan si no está |

Dos variables permiten abrir varias copias a la vez sin tocar la app instalada:

| Variable | Efecto |
|---|---|
| `QMO_DATA_DIR` | Preferencias, registros, cachés y, en Windows, el perfil de WebView2 van a esta carpeta |
| `QMO_DEV_PORT` | Puerto del servidor de desarrollo de `pnpm dev` (1420 por defecto) |

---

## Colaboradores

Todas las personas con commits en este repositorio, incluida la última versión.
La lista la regenera [un workflow](.github/workflows/readme.yml), así que basta
con que se fusione un pull request para aparecer aquí.

<!-- contributors:start -->
<a href="https://github.com/AlexAdiaconitei" title="AlexAdiaconitei"><img src="https://avatars.githubusercontent.com/u/37024953?v=4&s=112" width="56" height="56" alt="AlexAdiaconitei" /></a>
<a href="https://github.com/ferran-zoundroom" title="ferran-zoundroom"><img src="https://avatars.githubusercontent.com/u/265328517?v=4&s=112" width="56" height="56" alt="ferran-zoundroom" /></a>
<!-- contributors:end -->

Los pull requests son bienvenidos. El historial completo está en el [grafo de
colaboradores](../../graphs/contributors), y las [incidencias
abiertas](../../issues) son un buen sitio por donde empezar.

---

## Apoyo y contacto

Proyecto personal hecho por necesidad. Si te resulta útil:

- ☕ **[Invítame a un café](https://buymeacoffee.com/ferran_vidal)**
- ✉️ **Email:** [ferranvidaldev@gmail.com](mailto:ferranvidaldev@gmail.com)
- 💼 **LinkedIn:** [ferran-vidal-belles](https://www.linkedin.com/in/ferran-vidal-belles/)

Issues y PRs bienvenidos. No prometo soporte instantáneo, pero leo todo.

---

## Licencia

MIT — ver [LICENSE](LICENSE).

**Autor:** [Ferran Vidal Bellés](https://github.com/FerranVidalBelles)
