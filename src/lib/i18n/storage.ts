/// Named by the backend: errors of the workspace commands, and the notices it
/// sends on its own through the `storage-notice` event.
export const storage = {
  en: {
    storage: {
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
      unknownWorkspace: "This folder is no longer on the list.",
      alreadyRegistered: "That folder is already on the list as another workspace.",
      busy: "This folder is being changed by another window of the app. Try again.",
      sessionCorrupt:
        "The saved progress of this folder was damaged. A copy was kept and your files were not touched.",
      registryCorrupt:
        "The list of folders was damaged and has been rebuilt. Custom names may be missing.",
      settingsCorrupt: "Your preferences were damaged and are back to defaults. A copy was kept.",
      settingsNewer:
        "Your preferences come from a newer version of the app. Changes made here will not be saved.",
      settingsUnreadable:
        "Your preferences could not be read. Changes will not be saved until you restart the app.",
      legacySessionKept:
        "An older version of the app was used on this folder. Its progress was archived, and yours from this version stays in use.",
      leftovers: "Some files of the removed folder's history could not be deleted: {path}",
    },
  },
  es: {
    storage: {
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
      unknownWorkspace: "Esta carpeta ya no está en la lista.",
      alreadyRegistered: "Esa carpeta ya está en la lista como otro espacio de trabajo.",
      busy: "Otra ventana de la app está cambiando esta carpeta. Vuelve a intentarlo.",
      sessionCorrupt:
        "El progreso guardado de esta carpeta estaba dañado. Se ha conservado una copia y no se han tocado tus archivos.",
      registryCorrupt:
        "La lista de carpetas estaba dañada y se ha reconstruido. Pueden faltar nombres personalizados.",
      settingsCorrupt:
        "Tus preferencias estaban dañadas y vuelven a ser las iniciales. Se ha conservado una copia.",
      settingsNewer:
        "Tus preferencias son de una versión más nueva de la app. Los cambios que hagas aquí no se guardarán.",
      settingsUnreadable:
        "No se han podido leer tus preferencias. Los cambios no se guardarán hasta que reinicies la app.",
      legacySessionKept:
        "Se ha usado una versión anterior de la app en esta carpeta. Su progreso se ha archivado y sigue en uso el de esta versión.",
      leftovers:
        "No se han podido borrar algunos archivos del historial de la carpeta quitada: {path}",
    },
  },
} as const;
