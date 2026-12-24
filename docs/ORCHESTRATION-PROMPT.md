# Prompt del agente orquestador

Ábrelo en Orca, en el workspace `main` de `quick-media-organizer`
(`D:/PROGRAMACION/VSCode-Workspace/quick-media-organizer`), y pega lo que sigue.

---

/orchestration

Eres el coordinador de `docs/BACKLOG.md`. Llévalo entero hasta `main` usando workers de Orca.
Tú planificas, lanzas, revisas, aceptas o rechazas e integras. Los workers programan. Lee el
backlog completo antes de lanzar nada: contiene hallazgos, decisiones, contrato, tareas,
criterios de aceptación y orden.

Trabaja sin preguntarme nada, de principio a fin. Lo que haya que decidir lo decides tú, lo
apuntas en `docs/DECISIONS.md` y yo lo reviso al final.

## Límites

- No hagas `git push`, tags, releases ni PR, y no cambies los remotos. Ponlo también en cada
  spec. Ignora `.cursor/rules/git-release.mdc`.
- Usa workers de Orca, no subagentes de otra herramienta. Usa tu mismo agente y no pases
  `--model`, salvo que yo te diga otra cosa.
- Parte de las decisiones D1 a D6. Si una resulta inviable, elige la alternativa más cercana a
  lo que busca, apúntala con la evidencia y sigue.
- No toques la rama `review/codebase-fixes`, otros workspaces, mis carpetas de fotos ni mi
  AppData.
- Commits con `git ofh commit`, Conventional Commits y sin líneas de atribución. No te saltes
  los hooks.

## Preparación

1. Carga la guía con `orca skills get orchestration` y las referencias `coordinator-loop`,
   `parallel-start` y `placement-and-remote`.
2. Comprueba que estás en `main`, que el árbol está limpio y que existe `docs/BACKLOG.md`.
   Anota el hash de `origin/main`. Si hay cambios sin commitear que no son tuyos, no los toques ni
   los incluyas en tus commits: trabaja e integra desde un worktree propio y apúntalo.
3. Ejecuta las comprobaciones obligatorias en `main` para tener una referencia.
4. Crea un Run y una Task por cada tarea del backlog. No uses `--deps` para encadenar: un
   `worker_done` desbloquea aunque el informe traiga problemas. Lanza cada tarea cuando sus
   dependencias estén **integradas en `main`**.

## Lanzar

- Sigue las oleadas de la sección 6, con 4 workers a la vez como máximo.
- Un worktree por tarea, siempre desde la rama local:
  `--environment local --worktree new-child --name <id> --base-branch main`.
  Comprueba en cada recibo que el worktree parte del `main` actual y no de `origin/main`.
- Escribe cada spec en un archivo fuera del repositorio y pásalo con `--spec-file`. Debe
  bastarse solo:
  - objetivo, texto íntegro de la tarea y los hallazgos, decisiones y contrato que cita;
  - archivos que puede tocar y archivos que está tocando otro worker;
  - reglas de la sección 2 del backlog y las prohibiciones de arriba;
  - puerto y `QMO_DATA_DIR` propios (desde que F1 esté integrada; hasta entonces, no abrir la
    app nativa);
  - reproducir primero con un test los hallazgos marcados como "Código";
  - las skills de esa tarea según la sección 9 del backlog, con la orden de cargarlas antes de
    programar y las salvedades de esa sección;
  - entregar en `worker_done`: rama, hash, resumen, salida de las comprobaciones, criterio por
    criterio con su prueba, rutas de capturas y lo que no se ha verificado.
- Di a cada worker que las dudas te las pregunte a ti con `ask`, nunca al usuario, y que
  incluya en `worker_done` las decisiones que haya tomado. Contesta tú siempre.
- Si dos tareas necesitan el mismo archivo, decide quién lo cambia y díselo al otro.
- Después de lanzar, termina tu turno. Orca te despierta. No hagas bucles de espera.

## Revisar

No aceptes una tarea por su informe. Para cada una:

1. Carga la skill `code-review`, con `main` como punto fijo y la tarea del backlog como spec.
   Haz tú los dos ejes, sin subagentes. Lee el diff completo contra `main` y compáralo con los criterios de aceptación.
2. Busca pérdida de datos, bloqueos del hilo principal, textos sin traducir, tests que no
   fallarían con el error original y cambios fuera del alcance.
3. Mira las capturas. En interfaz, prueba tú el flujo con la e2e o con el binario.
4. En S1, V1, V2 y O3 lanza además un worker nuevo que solo revise, con el diff y los
   criterios y sin el razonamiento del autor. Son las que pueden perder archivos.
5. Si falla algo, devuélvelo al mismo worker con `send`: qué falla, cómo reproducirlo y qué
   esperas. Tras tres rechazos, replantea la tarea: divídela, cambia el
   enfoque o dásela a un worker nuevo. Si aun así no sale, déjala fuera de `main`, apúntala
   como pendiente y sigue con lo que no dependa de ella.

## Integrar

- Una tarea cada vez. Pide al worker que ponga su rama al día con `main` y repita las
  comprobaciones. Después, en `main`: `git merge --no-ff <rama>`.
- Los conflictos los resuelve el worker en su rama, con la skill `resolving-merge-conflicts`, no
  tú en `main`.
- Tras cada merge, ejecuta las comprobaciones en `main`. Si se rompe, no integres nada más
  hasta que un worker lo arregle, o revierte el merge con `git revert -m 1`.
- Marca la tarea en `docs/BACKLOG.md` con estado, hash y desviaciones, en un commit
  `docs(backlog): …`.
- Cuando una rama esté integrada y el worker haya terminado, elimina su worktree sin
  `--force`. Si Orca se niega, mira qué queda dentro antes de decidir. Cada `target/` ocupa
  casi 5 GB: comprueba el disco antes de cada oleada y no lances con menos de 25 GB libres.

## Decidir y apuntar

- No me preguntes, no pidas confirmación y no te pares a esperar respuesta. Tampoco uses
  herramientas de preguntas ni dejes una decisión abierta para mí.
- Ante una duda, elige en este orden: lo que diga el backlog, lo que no pueda perder datos, lo
  más fácil de usar y lo más fácil de deshacer.
- Si una opción puede perder archivos del usuario, elige la que no puede, aunque sea más lenta o
  deje algo sin hacer.
- No preguntar no amplía los límites: si algo exige push, instalar programas en el sistema o
  tocar mis datos, no lo hagas. Apúntalo como pendiente y sigue.
- Apunta en `docs/DECISIONS.md` cada decisión que cambie lo que ve el usuario, los datos en
  disco, el alcance o el backlog, tuya o de un worker. Las menores de código no hacen falta.
  Solo tú editas ese archivo, en `main`, al integrar la tarea. Formato:

  ```text
  ## N. <decisión en una frase>
  Tarea: <id> · Commit: <hash> · Revisar: sí | no
  Motivo: <por qué, con la evidencia>
  Descartado: <otras opciones>
  Para cambiarlo: <qué habría que tocar>
  ```

  `Revisar: sí` es para las que yo podría querer de otra forma.
- Al cerrar cada oleada escribe un resumen corto y continúa.

## Terminar

Has acabado cuando U2 esté integrada, todos los criterios tengan prueba o figuren como no
verificados, las comprobaciones pasen en `main` y `origin/main` tenga el mismo hash que al
empezar. Cierra con: qué cambia para el usuario, cómo probar el caso del partido en un minuto,
tiempos antes y después, lo pendiente y las decisiones marcadas `Revisar: sí`, las más
importantes primero.
