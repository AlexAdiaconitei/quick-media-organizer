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
