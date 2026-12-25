export const preview = {
  en: {
    preview: {
      preparing: "Preparing preview…",
      copying: "Making a copy this app can play. The original does not change.",
      lightStarting:
        "This computer cannot play this video directly. Making a light version (540p); it starts playing in a moment.",
      proxyHint: "Compatible preview copy. The original file is unchanged.",
      lightHint: "Light version (540p). The original file is unchanged.",
      lightMaking: "Light version (540p): {percent}% ready",
      lightStopped: "Light version (540p) stopped at {percent}%",
      waitingForPart: "This part is being prepared…",
      progress: "Preview copy",
      cancel: "Cancel",
      resume: "Continue",
      retry: "Try again",
      failedCancelled: "The preview copy was cancelled.",
      failedNoFfmpeg:
        "This app cannot play this video directly. Install FFmpeg to make a copy it can play.",
      failedNoSpace: "There is not enough free disk space to make a copy this app can play.",
      failedUnreadable: "This video cannot be played here. The file may be damaged.",
      openExternal: "Open in default app",
      imageFailed: "This file could not be previewed.",
      imageEmpty: "The file is empty (0 bytes). It may be a failed download.",
      imageTooSmall: "The file is too small to be a valid image.",
      imageContentMismatch:
        "The extension does not match the file contents. It may be a broken download or cache placeholder.",
      imageUnknown:
        "The built-in preview could not decode this image. Try opening it in Preview or Photos.",
      imageNoFfmpeg: "FFmpeg is needed to show this format. Install it and reopen the photo.",
    },
    thumbnail: {
      unreadable: "Cannot be read",
      noFfmpeg: "Needs FFmpeg",
    },
  },
  es: {
    preview: {
      preparing: "Preparando vista previa…",
      copying: "Creando una copia que esta app puede reproducir. El original no cambia.",
      lightStarting:
        "Este equipo no puede reproducir este vídeo directamente. Creando una versión ligera (540p); empezará a verse enseguida.",
      proxyHint: "Copia compatible para la vista previa. El archivo original no cambia.",
      lightHint: "Versión ligera (540p). El archivo original no cambia.",
      lightMaking: "Versión ligera (540p): {percent} % lista",
      lightStopped: "Versión ligera (540p) detenida al {percent} %",
      waitingForPart: "Preparando esta parte…",
      progress: "Copia para la vista previa",
      cancel: "Cancelar",
      resume: "Continuar",
      retry: "Reintentar",
      failedCancelled: "Se ha cancelado la copia para la vista previa.",
      failedNoFfmpeg:
        "Esta app no puede reproducir este vídeo directamente. Instala FFmpeg para crear una copia que sí pueda.",
      failedNoSpace: "No hay espacio libre suficiente para crear una copia que esta app pueda reproducir.",
      failedUnreadable: "Este vídeo no se puede reproducir aquí. Puede que el archivo esté dañado.",
      openExternal: "Abrir en app predeterminada",
      imageFailed: "No se pudo previsualizar este archivo.",
      imageEmpty: "El archivo está vacío (0 bytes). Puede ser una descarga fallida.",
      imageTooSmall: "El archivo es demasiado pequeño para ser una imagen válida.",
      imageContentMismatch:
        "La extensión no coincide con el contenido. Puede ser una descarga rota o un caché incompleto.",
      imageUnknown:
        "La vista previa integrada no pudo decodificar esta imagen. Prueba a abrirla en Vista Previa o Fotos.",
      imageNoFfmpeg: "Hace falta FFmpeg para mostrar este formato. Instálalo y vuelve a abrir la foto.",
    },
    thumbnail: {
      unreadable: "No se puede leer",
      noFfmpeg: "Requiere FFmpeg",
    },
  },
} as const;
