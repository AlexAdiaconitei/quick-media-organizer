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
