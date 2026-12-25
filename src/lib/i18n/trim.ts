export const trim = {
  en: {
    trim: {
      title: "Trim video",
      lossless: "Lossless",
      ffmpegMissing:
        "Install FFmpeg to trim videos ({command}). No quality is lost — streams are copied, not re-encoded.",
      howItWorks: "How trimming works",
      start: "Start",
      end: "End",
      kept: "Keeping {duration}",
      setStart: "Cut front here",
      setEnd: "Cut back here",
      reset: "Reset",
      apply: "Apply trim only",
      openEditor: "Open in the editor",
      enterSavesToo: "Enter applies the trim and saves the name together.",
      savedWithRename: "Trimmed and saved",
      hint: "Play the video, pause where you want to cut, then press {startKey} (front) or {endKey} (back). From the name field, {startAlt} and {endAlt}.",
      keyframeNote: "Stream copy keeps 100% quality. The video may start a little before your marker, at the previous keyframe.",
      replacesOriginal:
        "Trimming rewrites the video file in place. A copy of the original is kept in {folder} and {key} restores it.",
      applied:
        "Trimmed. The player is showing the trimmed file now ({size}). The original is in the backups folder — {key} to undo.",
    },
  },
  es: {
    trim: {
      title: "Recortar vídeo",
      lossless: "Sin pérdida",
      ffmpegMissing: "Instala FFmpeg para recortar ({command}). No se pierde calidad — se copian los streams, sin re-codificar.",
      howItWorks: "Cómo funciona el recorte",
      start: "Inicio",
      end: "Final",
      kept: "Se conserva {duration}",
      setStart: "Cortar delante aquí",
      setEnd: "Cortar detrás aquí",
      reset: "Restablecer",
      apply: "Solo recortar",
      openEditor: "Abrir en el editor",
      enterSavesToo: "Enter aplica el recorte y guarda el nombre a la vez.",
      savedWithRename: "Recortado y guardado",
      hint: "Reproduce el vídeo, pausa donde quieras cortar y pulsa {startKey} (delante) o {endKey} (detrás). Desde el campo de nombre, {startAlt} y {endAlt}.",
      keyframeNote: "La copia de stream mantiene el 100% de calidad. El vídeo puede empezar un poco antes de tu marca, en el fotograma clave anterior.",
      replacesOriginal:
        "Recortar reescribe el archivo de vídeo en su sitio. Se guarda una copia del original en {folder} y {key} la restaura.",
      applied:
        "Recortado. El reproductor ya muestra el archivo recortado ({size}). El original está en la carpeta de copias — {key} para deshacer.",
    },
  },
} as const;
