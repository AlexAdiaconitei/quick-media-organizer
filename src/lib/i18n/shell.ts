export const shell = {
  en: {
    appTitle: "Quick Media Organizer",
    common: {
      ok: "OK",
      cancel: "Cancel",
      close: "Close",
    },
    notices: {
      label: "Errors",
      dismiss: "Close this message",
      unexpected:
        "Something went wrong: {detail} — Try again. If it happens again, the error log in Options has the details.",
    },
    sidePanel: {
      tabs: "This file",
      tabRename: "Rename",
      tabOptimize: "Optimize",
      optimizeNow: "Optimize now",
      advanced: "Advanced options…",
      optimizeFileHint:
        "Writes the converted copy into _optimized/ next to the file. The original is untouched.",
    },
  },
  es: {
    appTitle: "Quick Media Organizer",
    common: {
      ok: "OK",
      cancel: "Cancelar",
      close: "Cerrar",
    },
    notices: {
      label: "Errores",
      dismiss: "Cerrar este mensaje",
      unexpected:
        "Algo ha fallado: {detail} — Prueba otra vez. Si vuelve a pasar, el registro de errores de Opciones tiene los detalles.",
    },
    sidePanel: {
      tabs: "Este archivo",
      tabRename: "Renombrar",
      tabOptimize: "Optimizar",
      optimizeNow: "Optimizar ahora",
      advanced: "Opciones avanzadas…",
      optimizeFileHint:
        "Escribe la copia convertida en _optimized/ junto al archivo. El original no se toca.",
    },
  },
} as const;
