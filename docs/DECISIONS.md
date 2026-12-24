# Decisiones tomadas durante el backlog

Las toma el coordinador, propias o propuestas por un worker. `Revisar: sí` marca las que el
usuario podría querer de otra forma.

## 1. Si el vídeo cambia mientras se recorta, no se reemplaza nada
Tarea: F3 · Commit: 35f7b4e · Revisar: no
Motivo: el recorte ya no bloquea la app, así que el archivo puede moverse, borrarse o cambiar
mientras ffmpeg trabaja. Se compara tamaño y fecha antes de reemplazar y se avisa.
Descartado: seguir con el mutex tomado; reemplazar sin comprobar, que podría perder la versión nueva.
Para cambiarlo: `trim.rs`, `trim_with`.

## 2. Una detección de codificadores que agota el tiempo no se guarda
Tarea: F3 · Commit: 35f7b4e · Revisar: no
Motivo: un controlador ocupado parece una GPU ausente. El resultado vale para esa sesión y se
vuelve a probar en la siguiente.
Descartado: guardarla y dejar la GPU desactivada hasta pulsar "Volver a detectar".
Para cambiarlo: `capabilities.rs`, `Detection::conclusive`.

## 3. Las comprobaciones de `main` se ejecutan en el worktree del coordinador
Tarea: coordinación · Commit: 35f7b4e · Revisar: no
Motivo: el coordinador trabaja en `graysby`, no en el checkout de `main`. Los merges se hacen en
ese checkout y las comprobaciones en `graysby`, avanzado al mismo commit, para no crear otro
`target/` de 5 GB.
Descartado: compilar también en el checkout principal.
Para cambiarlo: nada en el código.

## 4. `QMO_DATA_DIR` inutilizable da error, nunca cae a las carpetas reales
Tarea: F1 · Commit: a2f0431 · Revisar: no
Motivo: quien define la variable cuenta con no tocar sus datos.
Descartado: avisar y seguir con AppData.
Para cambiarlo: `app_paths.rs`, `parse_root`.

## 5. En la línea de tiempo, `I` y `O` marcan un tramo y `Supr` lo quita
Tarea: V3 · Commit: 7c4c4c0 · Revisar: sí
Motivo: es el flujo del partido: ir al inicio, marcar, ir al final, quitar. Sin marcas, `Supr` quita
la parte seleccionada. Con una sola marca, el tramo va de la marca al cursor, o del inicio del vídeo
a la marca si solo hay `O`.
Descartado: que `I` y `O` recorten los bordes de lo que se conserva, como en otros editores.
Para cambiarlo: `src/lib/editor/editor.svelte.ts`, `marked` y `remove`.

## 6. Una parte conservada dura al menos 100 ms
Tarea: V3 · Commit: 7c4c4c0 · Revisar: no
Motivo: los restos más cortos son descuidos del puntero. Al quitar un tramo, también desaparecen; se
puede deshacer.
Descartado: conservar cualquier duración.
Para cambiarlo: `src/lib/editor/segments.ts`, `MIN_SEGMENT_MS`.

## 7. `Supr` también borra con el foco en el nombre si está vacío
Tarea: O4 · Commit: 4e101b1 · Revisar: sí
Motivo: el campo recupera el foco en cada archivo, así que si no la tecla no serviría. El archivo va a
`_deleted/` y se deshace con Ctrl+Z. Mantenerla pulsada no borra uno tras otro.
Descartado: exigir quitar antes el foco del campo.
Para cambiarlo: `src/lib/keyboard/contexts.ts`, `rename.trash`.

## 8. La carpeta destino sigue activa al terminar, empezar de nuevo y reabrir el álbum
Tarea: O4 · Commit: 4e101b1 · Revisar: sí
Motivo: el backlog dice "hasta Esc o cambiarla". El aviso de carpeta activa está siempre a la vista.
Descartado: desactivarla al cerrar el álbum.
Para cambiarlo: `state.rs`, `restart_queue` y la apertura de la sesión.

## 9. Mientras llega el siguiente archivo se ignoran guardar, borrar y deshacer
Tarea: O4 · Commit: 4e101b1 · Revisar: no
Motivo: evita actuar sobre un archivo que aún no se ha visto. Dura milisegundos.
Descartado: ponerlas en cola.
Para cambiarlo: `src/lib/state/workspace.svelte.ts`, `#run`.

## 10. Un recorte de .mts, .m2ts, .ts o .mpg pasa a ser .mp4 (o .mkv) y cambia de nombre en la cola
Tarea: V1 · Commit: 1a18089 · Revisar: sí
Motivo: esos formatos no se pueden escribir de forma fiable sin recodificar. Deshacer devuelve el original.
Algunos `.avi` siguen la misma regla.
Descartado: recodificar o rechazar el recorte.
Para cambiarlo: `src-tauri/src/cut/container.rs`, `for_copy`.

## 11. Al deshacer, un archivo que ocupe el sitio se aparta como «nombre (2)»
Tarea: V1 · Commit: 1a18089 · Revisar: sí
Motivo: antes se borraba o se pisaba sin avisar. Un recorte hecho con una versión anterior también se aparta,
porque no se puede saber si cambió.
Descartado: negarse a deshacer; borrar el resultado siempre.
Para cambiarlo: `state.rs`, `files_in_the_way`.

## 12. El recorte avisa cuando empieza medio segundo o más antes de la marca
Tarea: V1 · Commit: 1a18089 · Revisar: no
Motivo: sin recodificar solo se puede empezar en un keyframe. Por debajo de medio segundo apenas se nota.
Descartado: avisar siempre; recodificar sin preguntar.
Para cambiarlo: `state.rs`, `NOTICEABLE_MS`.

## 13. Un corte dudoso se rechaza y el original no se toca
Tarea: V1 · Commit: 1a18089 · Revisar: no
Motivo: se comprueban duración, pistas, desfase y uniones antes de publicar. Los vídeos con fotogramas por
segundo muy variables pueden rechazarse aunque estén bien. El corte exacto se ofrece desde V4.
Descartado: publicar con un aviso.
Para cambiarlo: `src-tauri/src/cut/verify.rs`.

## 14. Las pistas de datos, las portadas y los capítulos no pasan al recorte
Tarea: V1 · Commit: 1a18089 · Revisar: sí
Motivo: la telemetría y el código de tiempo no se cortan de forma fiable, y los capítulos apuntarían a tiempos
del vídeo entero. Se avisa de las pistas; el original queda en la copia.
Descartado: rechazar esos vídeos.
Para cambiarlo: `src-tauri/src/cut/container.rs`, `select_tracks`.
