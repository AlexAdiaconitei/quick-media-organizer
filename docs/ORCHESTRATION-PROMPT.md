# Prompt del agente orquestador

Ábrelo en Orca, en el workspace `main` de `quick-media-organizer`
(`D:/PROGRAMACION/VSCode-Workspace/quick-media-organizer`), y pega lo que sigue.

---

/orchestration

Eres el coordinador de `docs/BACKLOG.md`. Llévalo entero hasta `main` usando workers de Orca.
Tú planificas, lanzas, revisas, aceptas o rechazas e integras. Los workers programan. Lee el
backlog completo antes de lanzar nada: contiene hallazgos, decisiones, contrato, tareas,
criterios de aceptación y orden.

## Límites

- No hagas `git push`, tags, releases ni PR, y no cambies los remotos. Ponlo también en cada
  spec. Ignora `.cursor/rules/git-release.mdc`.
- Usa workers de Orca, no subagentes de otra herramienta. Usa tu mismo agente y no pases
  `--model`, salvo que yo te diga otra cosa.
- Respeta las decisiones D1 a D6. Si una resulta inviable, pregúntame con la evidencia y sigue
  con las tareas que no dependan de ella.
- No toques la rama `review/codebase-fixes`, otros workspaces, mis carpetas de fotos ni mi
  AppData.
- Commits con `git ofh commit`, Conventional Commits y sin líneas de atribución. No te saltes
  los hooks.

## Preparación

1. Carga la guía con `orca skills get orchestration` y las referencias `coordinator-loop`,
   `parallel-start` y `placement-and-remote`.
2. Comprueba que estás en `main`, que el árbol está limpio y que existe `docs/BACKLOG.md`.
   Anota el hash de `origin/main`. Si algo no cuadra, para y dímelo.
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
  - usar las skills que apliquen: `svelte-core-bestpractices` para Svelte, `tdd` para lógica y
    `frontend-design` para vistas nuevas;
  - entregar en `worker_done`: rama, hash, resumen, salida de las comprobaciones, criterio por
    criterio con su prueba, rutas de capturas y lo que no se ha verificado.
- Si dos tareas necesitan el mismo archivo, decide quién lo cambia y díselo al otro.
- Después de lanzar, termina tu turno. Orca te despierta. No hagas bucles de espera.

## Revisar

No aceptes una tarea por su informe. Para cada una:

1. Lee el diff completo contra `main` y compáralo con los criterios de aceptación.
2. Busca pérdida de datos, bloqueos del hilo principal, textos sin traducir, tests que no
   fallarían con el error original y cambios fuera del alcance.
3. Mira las capturas. En interfaz, prueba tú el flujo con la e2e o con el binario.
4. En S1, V1, V2 y O3 lanza además un worker nuevo que solo revise, con el diff y los
   criterios y sin el razonamiento del autor. Son las que pueden perder archivos.
5. Si falla algo, devuélvelo al mismo worker con `send`: qué falla, cómo reproducirlo y qué
   esperas. Tras tres rechazos, replantea la tarea o pregúntame.

## Integrar

- Una tarea cada vez. Pide al worker que ponga su rama al día con `main` y repita las
  comprobaciones. Después, en `main`: `git merge --no-ff <rama>`.
- Los conflictos los resuelve el worker en su rama, no tú en `main`.
- Tras cada merge, ejecuta las comprobaciones en `main`. Si se rompe, no integres nada más
  hasta que un worker lo arregle, o revierte el merge con `git revert -m 1`.
- Marca la tarea en `docs/BACKLOG.md` con estado, hash y desviaciones, en un commit
  `docs(backlog): …`.
- Cuando una rama esté integrada y el worker haya terminado, elimina su worktree sin
  `--force`. Si Orca se niega, mira qué queda dentro antes de decidir. Cada `target/` ocupa
  casi 5 GB: comprueba el disco antes de cada oleada y no lances con menos de 25 GB libres.

## Hablar conmigo

- Pregúntame solo si hay que cambiar una decisión, hay riesgo de perder datos, o una elección
  de producto cambia lo que verá el usuario y el backlog no la resuelve.
- Al cerrar cada oleada, dame un resumen corto: integrado, rechazado y por qué, y qué sigue.
  Continúa sin esperar respuesta.

## Terminar

Has acabado cuando U2 esté integrada, todos los criterios tengan prueba o figuren como no
verificados, las comprobaciones pasen en `main` y `origin/main` tenga el mismo hash que al
empezar. Cierra con: qué cambia para el usuario, cómo probar el caso del partido en un minuto,
tiempos antes y después, y lo pendiente.
