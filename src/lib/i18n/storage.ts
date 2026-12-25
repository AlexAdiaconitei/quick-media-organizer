/// Named by the backend: errors of the workspace commands, and the notices it
/// sends on its own through the `storage-notice` event.
export const storage = {
  en: {
    storage: {
      blockReverted:
        "Files were being moved when the app closed. Every one is back where it was.",
      blockUnclear:
        "Files were being moved when the app closed, and its notes about them are damaged. If you miss any, look in Options > Storage.",
      unavailable:
        "This folder is not available. Connect its disk, or open it from where it is now.",
      unreadable:
        "A file with your saved work could not be read, so nothing was changed. Close other programs that may be using it and try again.",
      newerVersion:
        "This was saved by a newer version of the app. Update to use it; nothing was changed.",
      saveFailed:
        "Your progress could not be saved. Check that there is free disk space; the app keeps trying.",
      closeSaveFailed:
        "Your latest progress could not be saved. Free some disk space, or close again to leave without saving it.",
      closeActionRunning:
        "Files are still being moved. Wait a moment and close again; closing now could leave that change without undo.",
      /// These three are questions: asking again with `confirmed` goes ahead.
      differentAlbum:
        "This does not look like the same album: none of its files are in that folder. Use it anyway?",
      unusedSession:
        "This folder also has progress saved by an older version of the app, which was never used here. Removing it deletes that history too. Remove it anyway?",
      otherSession:
        "That folder also has progress saved by an older version of the app. If it is the same album, go on: yours from this version stays in use and the other is archived. If it is not, open it as a separate folder. Go on?",
      batchNotUndoable:
        "This batch does not belong to any folder on your list, so it cannot be undone from the app. Your originals were kept in {path}",
      editCorrupt: "The cuts saved for this video could not be read. They were kept aside, and it opens whole.",
      unknownWorkspace: "This folder is no longer on the list. Add it again to use it.",
      alreadyRegistered: "That folder is already on the list as another workspace. Open that one.",
      unfinishedJobs:
        "This folder has jobs that are not finished, so it cannot be removed from the list or located elsewhere yet. Wait for them or cancel them, and try again.",
      busy: "This folder is being changed by another window of the app. Try again.",
      newerSessionKept:
        "The history of {path} was saved by a newer version of the app. It was kept as it is; update to use it.",
      closedSessionCorrupt:
        "This batch cannot be finished yet, because the saved progress of its folder is damaged. Open that folder and then Jobs. The backups of your originals are safe.",
      sessionCorrupt:
        "The saved progress of this folder was damaged. A copy was kept and your files were not touched.",
      registryCorrupt:
        "The list of folders was damaged and has been rebuilt. Custom names may be missing.",
      settingsCorrupt: "Your preferences were damaged and are back to defaults. A copy was kept.",
      settingsNewer:
        "Your preferences come from a newer version of the app. Changes made here will not be saved. Update the app to keep them.",
      settingsUnreadable:
        "Your preferences could not be read. Changes will not be saved until you restart the app.",
      legacySessionKept:
        "An older version of the app was used on this folder. Its progress was archived, and yours from this version stays in use.",
      trimFinished:
        "The app was closed while {name} was being trimmed. The trim is complete, and it can be undone.",
      trimReturned:
        "The app was closed while {name} was being trimmed. The original is back in its place.",
      trimUnclear:
        "A trim was interrupted and its files have changed since, so nothing was touched. The original may be {name}, in the backups folder of this album.",
      originalsFound:
        "Files from an interrupted operation were found in this album ({count}). They may be originals: recover them in Options > Storage.",
      leftovers: "Some files of the removed folder's history could not be deleted: {path}",
    },
  },
  es: {
    storage: {
      blockReverted:
        "Se estaban moviendo archivos cuando se cerró la app. Todos vuelven a estar donde estaban.",
      blockUnclear:
        "Se estaban moviendo archivos cuando se cerró la app, y sus notas sobre ellos están dañadas. Si echas alguno en falta, mira en Opciones > Almacenamiento.",
      unavailable:
        "Esta carpeta no está disponible. Conecta su disco o ábrela desde donde esté ahora.",
      unreadable:
        "No se ha podido leer un archivo con tu progreso guardado, así que no se ha cambiado nada. Cierra otros programas que puedan estar usándolo y vuelve a intentarlo.",
      newerVersion:
        "Esto se guardó con una versión más nueva de la app. Actualiza para usarlo; no se ha cambiado nada.",
      saveFailed:
        "No se ha podido guardar tu progreso. Comprueba que haya espacio en el disco; la app lo sigue intentando.",
      closeSaveFailed:
        "No se ha podido guardar tu último progreso. Libera espacio en el disco o cierra otra vez para salir sin guardarlo.",
      closeActionRunning:
        "Todavía se están moviendo archivos. Espera un momento y vuelve a cerrar; si cierras ya, ese cambio podría quedarse sin deshacer.",
      differentAlbum:
        "No parece el mismo álbum: ninguno de sus archivos está en esa carpeta. ¿Usarla de todos modos?",
      unusedSession:
        "Esta carpeta tiene además un progreso guardado por una versión anterior de la app que nunca se ha usado aquí. Al quitarla se borra también ese historial. ¿Quitarla de todos modos?",
      otherSession:
        "Esa carpeta tiene además un progreso guardado por una versión anterior de la app. Si es el mismo álbum, continúa: seguirá en uso el de esta versión y el otro se archivará. Si no lo es, ábrela como una carpeta aparte. ¿Continuar?",
      batchNotUndoable:
        "Este lote no pertenece a ninguna carpeta de tu lista, así que no se puede deshacer desde la app. Tus originales se han conservado en {path}",
      editCorrupt: "No se han podido leer los cortes guardados de este vídeo. Se han apartado, y se abre entero.",
      unknownWorkspace: "Esta carpeta ya no está en la lista. Añádela otra vez para usarla.",
      alreadyRegistered: "Esa carpeta ya está en la lista como otro espacio de trabajo. Abre ese.",
      unfinishedJobs:
        "Esta carpeta tiene trabajos sin terminar, así que todavía no se puede quitar de la lista ni localizar en otro sitio. Espera a que acaben o cancélalos y vuelve a intentarlo.",
      busy: "Otra ventana de la app está cambiando esta carpeta. Vuelve a intentarlo.",
      newerSessionKept:
        "El historial de {path} se guardó con una versión más nueva de la app. Se ha dejado como estaba; actualiza para usarlo.",
      closedSessionCorrupt:
        "Este lote no se puede terminar todavía, porque el progreso guardado de su carpeta está dañado. Abre esa carpeta y después Trabajos. Las copias de tus originales están a salvo.",
      sessionCorrupt:
        "El progreso guardado de esta carpeta estaba dañado. Se ha conservado una copia y no se han tocado tus archivos.",
      registryCorrupt:
        "La lista de carpetas estaba dañada y se ha reconstruido. Pueden faltar nombres personalizados.",
      settingsCorrupt:
        "Tus preferencias estaban dañadas y vuelven a ser las iniciales. Se ha conservado una copia.",
      settingsNewer:
        "Tus preferencias son de una versión más nueva de la app. Los cambios que hagas aquí no se guardarán. Actualiza la app para conservarlos.",
      settingsUnreadable:
        "No se han podido leer tus preferencias. Los cambios no se guardarán hasta que reinicies la app.",
      legacySessionKept:
        "Se ha usado una versión anterior de la app en esta carpeta. Su progreso se ha archivado y sigue en uso el de esta versión.",
      trimFinished:
        "La app se cerró mientras se recortaba {name}. El recorte está completo y se puede deshacer.",
      trimReturned:
        "La app se cerró mientras se recortaba {name}. El original vuelve a estar en su sitio.",
      trimUnclear:
        "Un recorte se interrumpió y sus archivos han cambiado desde entonces, así que no se ha tocado nada. El original puede ser {name}, en la carpeta de copias de este álbum.",
      originalsFound:
        "En este álbum hay archivos de una operación interrumpida ({count}). Pueden ser originales: recupéralos en Opciones > Almacenamiento.",
      leftovers:
        "No se han podido borrar algunos archivos del historial de la carpeta quitada: {path}",
    },
  },
} as const;
