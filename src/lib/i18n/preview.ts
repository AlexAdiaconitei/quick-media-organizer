export const preview = {
  en: {
    preview: {
      preparing: "Preparing preview…",
      unsupportedFormat:
        "This format cannot play in the built-in preview (common with MKV and some AVI files).",
      proxyHint: "Compatible preview copy. The original file is unchanged.",
      openExternal: "Open in default app",
      imageFailed: "This file could not be previewed.",
      imageEmpty: "The file is empty (0 bytes). It may be a failed download.",
      imageTooSmall: "The file is too small to be a valid image.",
      imageContentMismatch:
        "The .jpg extension does not match the file contents. It may be a broken download or cache placeholder.",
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
      unsupportedFormat:
        "Este formato no se reproduce en la vista previa integrada (habitual con MKV y algunos AVI).",
      proxyHint: "Copia compatible para la vista previa. El archivo original no cambia.",
      openExternal: "Abrir en app predeterminada",
      imageFailed: "No se pudo previsualizar este archivo.",
      imageEmpty: "El archivo está vacío (0 bytes). Puede ser una descarga fallida.",
      imageTooSmall: "El archivo es demasiado pequeño para ser una imagen válida.",
      imageContentMismatch:
        "La extensión .jpg no coincide con el contenido. Puede ser una descarga rota o un caché incompleto.",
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
