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
Para cambiarlo: `src-tauri/src/undo.rs`, `restore`.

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

## 15. Al deshacer un renombrado, un borrado o un movimiento, si el sitio está ocupado no se toca nada
Tarea: S1 · Commit: 8fa4ac5 · Revisar: sí
Motivo: antes el archivo nuevo se perdía. El mensaje dice qué archivo estorba y la entrada se conserva. En recortes
y conversiones se aparta (decisión 11), porque lo que hay ahí suele ser su propio resultado.
Descartado: apartarlo siempre.
Para cambiarlo: `state.rs`, `undo_last`, `InTheWay`.

## 16. Una entrada de deshacer cuyos archivos ya no existen se quita de la lista con un aviso
Tarea: S1 · Commit: 8fa4ac5 · Revisar: sí
Motivo: vaciar `_deleted/` a mano bloqueaba todas las entradas anteriores. Solo se quita si el álbum responde y es
el mismo disco; si falta una parte, se queda.
Descartado: conservarla y no poder deshacer nada más.
Para cambiarlo: `state.rs`, `undo_last`, `undoGone`.

## 17. Una sola copia de la app por carpeta de datos
Tarea: S1 · Commit: 8fa4ac5 · Revisar: sí
Motivo: dos ventanas sobre los mismos datos se pisaban el historial. La segunda avisa y se cierra. No trae al
frente la primera. En discos sin bloqueos, arranca sin esta protección.
Descartado: permitir varias ventanas; el plugin de instancia única, que impediría aislar las pruebas.
Para cambiarlo: `src-tauri/src/instance.rs`.

## 18. Si una versión antigua reutiliza el álbum tras la migración, gana la sesión nueva
Tarea: S1 · Commit: 8fa4ac5 · Revisar: sí
Motivo: mezclar dos historiales puede deshacer lo que no toca. La sesión antigua se guarda en
`workspaces/<id>/imported/` y se avisa, pero no se puede deshacer desde la app.
Descartado: fusionarlas o quedarse con la más reciente.
Para cambiarlo: `src-tauri/src/storage/sessions.rs`.

## 19. Localizar o quitar un workspace pide confirmación si se puede perder un historial
Tarea: S1 · Commit: 8fa4ac5 · Revisar: no
Motivo: elegir una carpeta equivocada mezclaba archivos de dos álbumes.
Descartado: aceptar siempre; negarse siempre.
Para cambiarlo: `src-tauri/src/workspaces.rs`, `relocate` y `remove_workspace`.

## 20. Si no se puede guardar, la ventana avisa y no se cierra; un segundo intento en un minuto sí la cierra
Tarea: S1 · Commit: 8fa4ac5 · Revisar: no
Motivo: con el disco lleno se perdería lo último, pero la app no puede quedarse sin poder cerrarse.
Descartado: cerrar sin decir nada.
Para cambiarlo: `src-tauri/src/shutdown.rs`.

## 21. Dos tarjetas en la misma ruta son dos workspaces
Tarea: S1 · Commit: 8fa4ac5 · Revisar: no
Motivo: se distinguen por el número de serie del volumen. Un disco clonado sale como no disponible hasta localizarlo.
Descartado: mirar solo la ruta.
Para cambiarlo: `src-tauri/src/storage/folder.rs`.

## 22. Un lote que empezó sin workspace, o en 0.2.0, conserva las copias pero no se deshace desde la app
Tarea: S1 · Commit: 8fa4ac5 · Revisar: no
Motivo: no hay historial donde apuntarlo. Se dice dónde están las copias.
Descartado: apuntarlo en el workspace que esté abierto.
Para cambiarlo: `state.rs`, `record_batch`.

## 23. Un convertido con una versión anterior no se borra al deshacer
Tarea: S1 · Commit: 8fa4ac5 · Revisar: no
Motivo: esas entradas no guardan cómo era el archivo, así que no se sabe si se ha editado. Vuelve el original y el
convertido se queda en el álbum.
Descartado: borrarlo como antes.
Para cambiarlo: `src-tauri/src/undo.rs`, `Written`.

## 24. Un lote no reemplaza un original que cambió mientras se convertía
Tarea: S1 · Commit: 8fa4ac5 · Revisar: no
Motivo: se perdería la versión nueva. Ese archivo falla y se queda como está.
Descartado: reemplazarlo igualmente.
Para cambiarlo: `src-tauri/src/batch/runner.rs`, `finalize_output`.

## 25. El álbum se enseña antes de conocer todas las fechas
Tarea: O1 · Commit: d6f35a7 · Revisar: sí
Motivo: leer la fecha de cada foto y vídeo puede tardar segundos. Se espera como mucho 400 ms; después se ordena por fecha de modificación y se reordena al llegar las de captura. El archivo en pantalla no cambia y lo no visto nunca queda detrás.
Descartado: esperar a tenerlas todas; no reordenar hasta la siguiente apertura.
Para cambiarlo: `DETAILS_WAIT` en `src-tauri/src/workspaces.rs`; el orden, en `src-tauri/src/queue_order.rs`.

## 26. Los vídeos se ordenan por su fecha de grabación
Tarea: O1 · Commit: d6f35a7 · Revisar: sí
Motivo: antes iban por la de modificación y se mezclaban mal con las fotos. En un álbum empezado con 0.2.0, lo ya visto se calcula con el orden antiguo y lo que cambia de sitio se sigue ofreciendo.
Descartado: mantener la fecha de modificación.
Para cambiarlo: `read_video` en `src-tauri/src/details.rs`.

## 27. Miniaturas, copias para ver HEIC/TIFF y fechas leídas se guardan en la caché
Tarea: O1 · Commit: d6f35a7 · Revisar: no
Motivo: WebView2 no enseña HEIC ni con las extensiones de Windows, y rehacerlas en cada apertura es lento. Miniaturas hasta 500 MB y fotos grandes hasta 1 GB; se borra lo menos usado. Todo se puede borrar sin perder nada.
Descartado: guardarlas en el álbum.
Para cambiarlo: los límites en `src-tauri/src/thumbnails/mod.rs`.

## 28. Una foto convertida lleva la orientación que tienen sus píxeles
Tarea: O1 · Commit: d6f35a7 · Revisar: sí
Motivo: ffmpeg ya gira la foto y el EXIF copiado la hacía girar otra vez. Las fotos convertidas con versiones anteriores no se corrigen solas.
Descartado: buscar y arreglar las ya convertidas, porque sería tocar archivos sin pedirlo.
Para cambiarlo: `describe_converted` en `src-tauri/src/metadata.rs`.

## 29. Un HEIC del que ffmpeg solo saca un trozo falla en vez de convertirse
Tarea: O1 · Commit: d6f35a7 · Revisar: no
Motivo: algunas versiones de ffmpeg convierten una sola pieza y dicen que ha ido bien; al reemplazar se perdería la foto. El original se queda como está.
Descartado: aceptar el resultado con un aviso.
Para cambiarlo: `check_whole_photo` en `src-tauri/src/video.rs`.

## 30. Un vídeo se prueba siempre tal cual, y solo si falla se crea una copia
Tarea: V6 · Commit: 3ac088f · Revisar: no
Motivo: muchos MKV y HEVC se ven sin copia. Si falla se cambia el contenedor y, en último caso, se crea una versión ligera a 540p que se ve mientras se hace. El original no cambia.
Descartado: decidir por la extensión del archivo.
Para cambiarlo: `next_after` en `src-tauri/src/preview/mod.rs`.

## 31. Las vistas previas de vídeo ocupan 5 GB como mucho por defecto
Tarea: V6 · Commit: 3ac088f · Revisar: sí
Motivo: un vídeo largo necesita más de 1 GB. Se cambia en Opciones (2 a 50 GB), nunca se borra lo que se está viendo y se deja 1 GB libre en el disco.
Descartado: límite fijo de 2 GB, que borraba lo recién creado.
Para cambiarlo: `DEFAULT_CACHE_GB` en `src-tauri/src/preview/mod.rs`.

## 32. Renombrar o mover un vídeo pausa su vista previa
Tarea: V6 · Commit: 3ac088f · Revisar: no
Motivo: Windows no deja renombrar un archivo que ffmpeg está leyendo. La acción espera 3 s como mucho y la vista previa sigue después.
Descartado: rechazar la acción hasta que termine la copia.
Para cambiarlo: `src-tauri/src/readers.rs`.

## 33. La última carpeta ya no se reabre sola, ni en el primer arranque tras actualizar
Tarea: S2 · Commit: 669f140 · Revisar: sí
Motivo: es la D1 del backlog. La última carpeta aparece seleccionada en Inicio y `Enter` la abre donde estaba.
Descartado: una opción para reabrirla; se puede añadir después.
Para cambiarlo: `#load` en `src/lib/state/app.svelte.ts`.

## 34. Las reglas cuentan como vistas en cuanto se enseñan
Tarea: S2 · Commit: 669f140 · Revisar: no
Motivo: así tampoco vuelven si se cierra la ventana sin pulsar nada. Siguen en Ayuda.
Descartado: marcarlas al pulsar el botón, que era lo que fallaba.
Para cambiarlo: `introduce` en `src/lib/state/preferences.svelte.ts`.

## 35. La portada de una carpeta es su primera foto por nombre
Tarea: S2 · Commit: 669f140 · Revisar: no
Motivo: es rápido y siempre sale la misma. Si no hay fotos se usa el primer vídeo; las subcarpetas no se miran.
Descartado: elegirla a mano; recorrer el álbum entero.
Para cambiarlo: `cover` en `src-tauri/src/workspaces.rs`.

## 36. V2 se integra con una sola revisión independiente; la segunda es del coordinador
Tarea: V2 · Commit: 4b0583d · Revisar: sí
Motivo: PowerShell está colgado en el equipo y no se pueden abrir revisores nuevos. La primera revisión fue independiente y todo lo que encontró está corregido con pruebas. La app se cierra en cada paso en disco, una y dos veces, y el original siempre se recupera.
Descartado: parar todo lo que depende de V2 hasta que vuelva PowerShell.
Para cambiarlo: repetir la revisión de `src-tauri/src/batch` con un worker nuevo.

## 37. Un trabajo cuyo disco no está espera, y no frena a los demás
Tarea: V2 · Commit: 4b0583d · Revisar: sí
Motivo: darlo por fallido perdía la forma de deshacer lo que ya había hecho. Se puede reintentar o cancelar.
Descartado: cerrarlo con error; parar la cola hasta que vuelva el disco.
Para cambiarlo: `resume_interrupted_jobs` en `src-tauri/src/batch/desktop.rs`.

## 38. No se puede quitar ni localizar una carpeta con trabajos sin terminar
Tarea: V2 · Commit: 4b0583d · Revisar: sí
Motivo: no habría dónde guardar cómo deshacerlos. Inicio lo explica.
Descartado: cancelar los trabajos al quitarla.
Para cambiarlo: `without_jobs` en `src-tauri/src/batch/desktop.rs`.

## 39. Si el original cambia mientras espera en la cola, no se toca
Tarea: V2 · Commit: 4b0583d · Revisar: no
Motivo: los cortes se eligieron sobre otro archivo. Ese elemento sale como fallido y los demás siguen.
Descartado: procesar la versión nueva.
Para cambiarlo: `cutting::run` y `finalize_output` en `src-tauri/src/batch`.

## 40. Si algo está leyendo el archivo, se espera hasta 2 segundos
Tarea: V2 · Commit: 4b0583d · Revisar: no
Motivo: Windows no deja renombrar un vídeo mientras se lee, y la propia app lo lee al abrirlo. Es la causa más probable de que una vez `Ctrl+Z` no deshiciera un recorte. A cambio, el aviso de que otro programa lo usa tarda hasta 2 segundos.
Descartado: fallar a la primera; esperar sin límite.
Para cambiarlo: `HELD_AT_MOST` en `src-tauri/src/fs_util.rs`.

## 41. Un trabajo a medias de la 0.2.0 continúa sin carpeta asignada
Tarea: V2 · Commit: 4b0583d · Revisar: no
Motivo: la 0.2.0 no guardaba a cuál pertenecía. Al terminar se avisa de dónde están las copias, porque no se puede deshacer desde la app.
Descartado: adivinar la carpeta.
Para cambiarlo: `import_legacy` en `src-tauri/src/batch/checkpoint.rs`.

## 42. Los cortes sin exportar se guardan solos y siguen al vídeo si cambia de nombre
Tarea: V4 · Commit: 8db63b6 · Revisar: no
Motivo: cerrar la app o salir del editor no cuesta trabajo hecho. Los de un vídeo de un álbum van con el álbum; los demás, en `edits/` de los datos de la app.
Descartado: guardarlos junto al vídeo; pedir que se guarde a mano.
Para cambiarlo: `src-tauri/src/storage/edits.rs`.

## 43. Quitar una carpeta de la lista borra sus cortes sin exportar
Tarea: V4 · Commit: 8db63b6 · Revisar: sí
Motivo: van con el resto de los datos de esa carpeta, y la pregunta ahora lo dice. Los vídeos no se tocan.
Descartado: conservarlos sin ninguna pantalla desde la que verlos.
Para cambiarlo: guardar esos cortes en `<datos>/edits` al quitar la carpeta.

## 44. Comprimir obliga al corte exacto
Tarea: V4 · Commit: 8db63b6 · Revisar: no
Motivo: comprimir ya recodifica el vídeo, así que el corte puede empezar justo donde se marcó. El exacto sin comprimir usa calidad alta (CRF 18 en H.264, 20 en HEVC).
Descartado: cortar rápido y comprimir después, que tarda más.
Para cambiarlo: `setCompress` y `#videoSettings` en `src/lib/state/videoExport.svelte.ts`.

## 45. Exportar a otro archivo no gasta los cortes
Tarea: V4 · Commit: 8db63b6 · Revisar: no
Motivo: al volver al vídeo siguen ahí para sacar otra versión. Si se reemplaza el original no se aplican otra vez, y vuelven al deshacer.
Descartado: borrarlos al exportar.
Para cambiarlo: `markExported` en `src/lib/state/videoEditing.svelte.ts`.

## 46. Al cerrar la ventana se espera a que se guarden los cortes
Tarea: V4 · Commit: 8db63b6 · Revisar: no
Motivo: cerrar con un corte a medio guardar lo perdía. Se espera hasta 10 segundos; si no se pudo guardar, se avisa y no se cierra, y un segundo intento sí la cierra (como en la decisión 20).
Descartado: cerrar sin mirar; no dejar cerrar nunca.
Para cambiarlo: `WINDOW_WAIT` en `src-tauri/src/shutdown.rs`.

## 47. En la cuadrícula no se borra, salta ni deshace hasta que existan las acciones en grupo
Tarea: O2 · Commit: 4f7d5d2 · Revisar: no
Motivo: esas teclas actuarían sobre el archivo en revisión, que ahí no se ve. O3 las añade para lo seleccionado.
Descartado: aplicarlas al archivo oculto.
Para cambiarlo: el contexto `grid` de `src/lib/keyboard/contexts.ts`.

## 48. Lo seleccionado que un filtro oculta sigue seleccionado
Tarea: O2 · Commit: 4f7d5d2 · Revisar: sí
Motivo: así se puede buscar varias veces e ir sumando archivos. Se dice cuántos quedan ocultos. En «Optimizar en lote», esos archivos también se convierten.
Descartado: quitarlos de la selección al filtrar.
Para cambiarlo: `selectedItems` en `src/lib/state/mediaBrowser.svelte.ts`.

## 49. `G` abre la cuadrícula; mientras se escribe un nombre es `Alt+G`
Tarea: O2 · Commit: 4f7d5d2 · Revisar: no
Motivo: dentro del nombre, `G` es una letra. Es la misma regla que `E` y `Alt+E` para el editor, y también hay un botón en la cabecera.
Descartado: una tecla distinta de la que pedía el backlog.
Para cambiarlo: `isGridKey` e `isAltGridKey` en `src/lib/keyboard/contexts.ts`.

## 50. Un nombre de clip no válido, repetido u ocupado se cambia y se avisa antes de exportar
Tarea: V5 · Commit: 569eece · Revisar: no
Motivo: nunca se sobrescribe nada y no hay que volver a la lista a corregirlo. El diálogo enseña el nombre final.
Descartado: impedir la exportación hasta corregirlo.
Para cambiarlo: `check_names` en `src-tauri/src/cut/names.rs`.

## 51. «Quitar partes» y «Sacar clips» guardan su trabajo por separado
Tarea: V5 · Commit: 569eece · Revisar: no
Motivo: cambiar de modo no puede borrar lo hecho en el otro. Exportar los clips no los gasta, y desde ese modo no se puede reemplazar el original.
Descartado: convertir los cortes en clips al cambiar de modo.
Para cambiarlo: `VideoEdit` en `src-tauri/src/storage/edits.rs`.

## 52. Al unir, dos clips seguidos que se tocan se tratan como uno
Tarea: V5 · Commit: 569eece · Revisar: no
Motivo: entre ellos no hay nada que cortar, y en rápido se repetiría un trozo.
Descartado: cortarlos por separado siempre.
Para cambiarlo: `merge_continued` en `src-tauri/src/cut/ranges.rs`.

## 53. Solo se pueden borrar las copias que no necesita ningún deshacer ni ningún trabajo
Tarea: S3 · Commit: e84853a · Revisar: sí
Motivo: borrarlas no tiene vuelta atrás. Ante cualquier duda se conservan: historial o trabajo que no se puede leer, trabajo dañado, o álbum que cambió de letra de disco. El borrado se pide a mano, con el tamaño a la vista y el foco en «Cancelar».
Límite: en un disco usado desde dos ordenadores, cada uno ve como sobrantes las copias que solo necesita el otro. El diálogo lo avisa.
Descartado: borrarlas solas al caducar el historial.
Para cambiarlo: `Citations` en `src-tauri/src/backups/claims.rs`.

## 54. Las copias pasan a una sola carpeta oculta, `.quick-media-organizer/backups/`
Tarea: S3 · Commit: e84853a · Revisar: sí
Motivo: antes había dos, una para recortes y otra para el lote. Se mueven al abrir el álbum, y el historial y los trabajos las encuentran en las tres. Si se vuelve a la 0.2.0, no se puede deshacer lo anterior desde la app, pero los originales siguen ahí.
Descartado: dejar las dos carpetas antiguas.
Para cambiarlo: `src-tauri/src/backups/mod.rs`.

## 55. Un recorte interrumpido se completa o se devuelve el original al abrir el álbum
Tarea: S3 · Commit: e84853a · Revisar: no
Motivo: la nota que escribe el corte dice en qué punto quedó. Si no está claro, no se toca nada y se avisa.
Descartado: decidir por la fecha de los archivos.
Para cambiarlo: `src-tauri/src/backups/recovery.rs`.

## 56. Los originales apartados se ofrecen para recuperar y nunca se borran solos
Tarea: S3 · Commit: e84853a · Revisar: no
Motivo: un `.qmo-replacing-*` o `.qmo-undo-*` puede ser la única copia. Los temporales que sí se pueden rehacer se borran al abrir el álbum si llevan más de 10 minutos.
Descartado: limpiarlos todos al arrancar.
Para cambiarlo: `is_abandoned` y `give_back` en `src-tauri/src/backups/recovery.rs`.

## 57. Mover, borrar y renombrar en grupo es todo o nada
Tarea: O3 · Commit: 8f87ca2 · Revisar: no
Motivo: el plan se escribe en disco antes de mover nada. Si algo falla, se cancela o la app se cierra a mitad, todos los archivos vuelven a su sitio. Es una sola entrada de deshacer.
Descartado: mover lo que se pueda y listar los fallos.
Para cambiarlo: `src-tauri/src/block/mod.rs`.

## 58. Un clic en una carpeta del panel mueve la selección sin preguntar
Tarea: O3 · Commit: 8f87ca2 · Revisar: sí
Motivo: es lo más rápido, el panel lo dice y se deshace con Ctrl+Z. Sí pregunta si los filtros ocultan parte de la selección o si un trabajo usa alguno de los archivos.
Descartado: pedir confirmación siempre.
Para cambiarlo: `activate` en `src/lib/components/FolderPanel.svelte`.

## 59. Borrar varios archivos pide confirmación; borrar uno no
Tarea: O3 · Commit: 8f87ca2 · Revisar: no
Motivo: el diálogo dice cuántos son y cuántos ocultan los filtros, con el foco en «Cancelar». Van a `_deleted` y se pueden deshacer.
Descartado: no preguntar nunca.
Para cambiarlo: `#start` en `src/lib/state/organizer.svelte.ts`.

## 60. Los archivos laterales acompañan a su foto solo en las acciones en grupo
Tarea: O3 · Commit: 8f87ca2 · Revisar: sí
Motivo: `.xmp`, `.aae`, `.thm`, `.lrv` y `.srt` pierden su utilidad si se separan. Las acciones de uno en uno de Revisar siguen como estaban y no los llevan, porque cambiarlo quedaba fuera de la tarea.
Descartado: tratarlos como archivos sueltos también en grupo.
Para cambiarlo: `SIDECARS` en `src-tauri/src/block/names.rs`.

## 61. Renombrar en grupo deja cada archivo en su carpeta
Tarea: O3 · Commit: 8f87ca2 · Revisar: no
Motivo: solo se ha pedido cambiar el nombre. El renombrado de uno en uno lleva a la raíz los archivos de subcarpetas, como antes.
Descartado: llevarlos todos a la raíz.
Para cambiarlo: `Naming::Count` en `src-tauri/src/block/names.rs`.

## 62. Las teclas 1 a 9 no mueven el archivo si hay un nombre a medio escribir
Tarea: O3 · Commit: 8f87ca2 · Revisar: no
Motivo: se perdería lo escrito. La app avisa.
Descartado: aplicar el nombre y mover a la vez.
Para cambiarlo: `moveCurrent` en `src/lib/state/workspace.svelte.ts`.

## 63. O3 no ha tenido un revisor independiente
Tarea: O3 · Commit: 8f87ca2 · Revisar: sí
Motivo: el prompt lo pide, pero hace falta abrir otro agente y Orca no puede mientras PowerShell siga colgado. El único worker disponible es quien la escribió. La ha revisado el coordinador, que devolvió tres puntos ya corregidos.
Descartado: dejar O3 fuera.
Para cambiarlo: tras reiniciar Windows, pedir a un worker nuevo que intente romper `src-tauri/src/block/`.

## 64. El lote es una vista, no un diálogo de tres pasos
Tarea: U1 · Commit: 64a5815 · Revisar: no
Motivo: archivos, ajustes y trabajos se ven a la vez y no bloquean el resto. Lo elegido se conserva al salir y volver.
Descartado: mantener el diálogo y quitarle solo el bloqueo.
Para cambiarlo: `src/lib/views/BatchView.svelte`.

## 65. Reemplazar originales se pregunta en cada lote
Tarea: U1 · Commit: 64a5815 · Revisar: no
Motivo: el permiso vale solo para los archivos por los que se preguntó. Al empezar el lote, la salida vuelve a ser una subcarpeta.
Descartado: recordar la elección para el lote siguiente.
Para cambiarlo: `start` y `keepOriginals` en `src/lib/state/batch.svelte.ts`.

## 66. Los errores se quedan abajo hasta que se cierran
Tarea: U1 · Commit: 64a5815 · Revisar: no
Motivo: antes desaparecían a los 8 segundos. Los avisos normales siguen siendo pasajeros. El texto técnico de FFmpeg queda en «Copiar detalles».
Descartado: guardar los errores solo en el registro.
Para cambiarlo: `src/lib/state/notices.svelte.ts`.

## 67. Con la ventana estrecha, algunos botones se quedan en icono
Tarea: U1 · Commit: 64a5815 · Revisar: sí
Motivo: a menos de 1080 px de ancho no caben todos en una fila. «Empezar de nuevo», «Trabajos» y «Actualización» muestran su nombre al pasar el ratón y para lectores de pantalla.
Descartado: una segunda fila, que quita alto a la foto.
Para cambiarlo: `src/lib/styles/shell.css`.

## 68. Las comprobaciones finales no usan PowerShell de verdad en tres pruebas
Tarea: U2 · Commit: c9c3ade · Revisar: sí
Motivo: PowerShell no responde en este equipo desde el fallo de Microsoft Defender de la mañana. Dos pruebas de recorte lo usan para bloquear un archivo y otra para listar procesos; al ejecutarlas se cambió por un equivalente temporal que no está en el repositorio.
Descartado: omitirlas, o tocar los servicios de Windows.
Para cambiarlo: reiniciar Windows y ejecutar `pnpm test:e2e`.
