# PRIMUS Windows — batería de pruebas de aceptación

**Candidato:** rama `feature/windows-desktop-installer`  
**Equipo de referencia:** H81M-CT · Intel Core i3-4170 (2 núcleos/4 hilos) · 8 GB RAM · AMD Radeon R7 200 2 GB.  
**Modo esperado:** inferencia CPU, sin conexión a Internet después de instalar y disponer del modelo.

## Preparación

- [ ] Descargar el instalador generado por la ejecución verde de GitHub Actions.
- [ ] Comprobar que el archivo se llama `PRIMUS-Setup-x64.exe`.
- [ ] Tener el modelo `Qwen3.5-0.8B-Q4_K_M.gguf` (aprox. 542 MB). No viene dentro del instalador.
- [ ] No borrar ninguna base de datos anterior sin hacer copia de seguridad.

## Caso 01 — instalación limpia

1. Ejecutar `PRIMUS-Setup-x64.exe`.
2. Aceptar la instalación y mantener el acceso directo del menú Inicio.
3. Si se desea, marcar también el acceso directo del escritorio.
4. Comprobar que el instalador termina sin errores.

**Resultado esperado:** PRIMUS aparece en el menú Inicio y existen `PRIMUS.exe`, `primus-core.exe`, `llama-server.exe` y sus DLL en la carpeta de instalación.

Resultado: ______  Observaciones: ______________________________

## Caso 02 — primer inicio y carpeta del modelo

1. Abrir PRIMUS desde el menú Inicio o con doble clic en el acceso directo.
2. Pulsar **Abrir modelos**.
3. Copiar `Qwen3.5-0.8B-Q4_K_M.gguf` en esa carpeta.
4. Volver a PRIMUS y pulsar **Actualizar**.

**Resultado esperado:** la aplicación abre sin consola PowerShell y el GGUF aparece en la lista. La ruta es `%LOCALAPPDATA%\PRIMUS\models`.

Resultado: ______  Observaciones: ______________________________

## Caso 03 — carga real del modelo

1. Seleccionar Qwen.
2. Configurar 2 hilos y contexto 1024 o 2048.
3. Pulsar **Iniciar modelo**.
4. Esperar sin cerrar la ventana.

**Resultado esperado:** aparece el estado de carga y el indicador animado; al terminar cambia a «Modelo listo. Ya puedes conversar». La interfaz no debe quedar bloqueada.

Tiempo de carga: ______  Resultado: ______

## Caso 04 — conversación en español

Enviar, por separado:

- «Hola. Preséntate brevemente como PRIMUS.»
- «Responde en español: ¿para qué sirve una memoria persistente?»
- «Responde exactamente con la palabra PRUEBA_OK.»

**Resultado esperado:** respuestas visibles, interfaz utilizable y sin cierre inesperado. Registrar velocidad real en el i3-4170.

Resultado: ______  Tiempo aproximado por respuesta: ______

## Caso 05 — continuidad dentro de la sesión

1. Enviar: «Recuerda esta palabra de prueba: NARANJA-731».
2. Después preguntar: «¿Qué palabra te dije que recordaras?»

**Resultado esperado:** el modelo recupera el dato por el historial/contexto de la sesión si sigue disponible. Esto no prueba la memoria entre reinicios.

Resultado: ______

## Caso 06 — persistencia entre reinicios

1. Cerrar PRIMUS usando la X.
2. Volver a abrir PRIMUS e iniciar el mismo modelo.
3. Preguntar: «¿Qué palabra de prueba te dije en la conversación anterior?»

**Resultado esperado:** el episodio anterior queda guardado en SQLite y puede recuperarse si la búsqueda encuentra términos coincidentes. Los episodios son contexto no verificado, no hechos aprobados.

Resultado: ______

## Caso 07 — configuración persistente

1. Cambiar hilos a 1 y contexto a 1024.
2. Cerrar la aplicación y abrirla otra vez.

**Resultado esperado:** se restauran los valores de `%LOCALAPPDATA%\PRIMUS\desktop.conf`.

Resultado: ______

## Caso 08 — cierre del motor

1. Iniciar el modelo y esperar a que quede listo.
2. Cerrar la ventana con la X.
3. Revisar el Administrador de tareas.

**Resultado esperado:** PRIMUS termina y no deja procesos llama-server activos. Si una generación está en curso, el cierre puede tardar unos segundos.

Resultado: ______

## Caso 09 — funcionamiento sin Internet

1. Desconectar Wi-Fi/Ethernet.
2. Abrir PRIMUS, iniciar el GGUF local y enviar una pregunta.

**Resultado esperado:** la inferencia funciona sin conexión. La descarga inicial del instalador y del GGUF sí requiere Internet.

Resultado: ______

## Caso 10 — reinicio del equipo y persistencia de la base

1. Cerrar PRIMUS correctamente y reiniciar Windows.
2. Abrir PRIMUS y conversar.
3. Confirmar que existe `%LOCALAPPDATA%\PRIMUS\primus.db`.

**Resultado esperado:** PRIMUS inicia y conserva los episodios previos; no crea una base vacía en cada ejecución.

Resultado: ______

## Caso 11 — modelo inválido o ausente

1. Mover temporalmente el GGUF fuera de la carpeta o probar una copia incompleta.
2. Pulsar **Actualizar** e intentar iniciar.
3. Restaurar el archivo válido.

**Resultado esperado:** la interfaz informa que falta un modelo o el motor rechaza el archivo inválido con un error legible, sin cierre silencioso.

Resultado: ______

## Caso 12 — desinstalación y datos personales

1. Desinstalar PRIMUS desde Aplicaciones instaladas.
2. Comprobar que se elimina la carpeta de instalación.
3. Revisar que los datos en `%LOCALAPPDATA%\PRIMUS` no se confunden con los binarios.

**Resultado esperado:** se desinstalan los binarios. La base y los modelos del usuario deben conservarse salvo que el usuario decida borrarlos manualmente.

Resultado: ______


## Caso 13 — entregas progresivas y continuación

1. Configurar **Entrega (~palabras)** en 100 y **Máximo total** en 300.
2. Iniciar el modelo.
3. Pedir una explicación extensa y estructurada que necesite varias secciones.
4. Observar la interfaz mientras PRIMUS genera y continúa.

**Resultado esperado:** la primera entrega aparece antes de terminar toda la respuesta; la aplicación muestra el estado de continuación; el texto siguiente avanza sin repetir párrafos o encabezados ya entregados. La respuesta completa queda guardada como un solo episodio.

Resultado: ______  Número de entregas: ______  Observaciones: ______________________________

## Caso 14 — límite total configurable

1. Mantener 100 palabras por entrega y 150 palabras como máximo total.
2. Pedir una respuesta deliberadamente extensa.
3. Contar las palabras entregadas, sin incluir el aviso final del sistema.

**Resultado esperado:** el contenido del modelo no supera 150 palabras; PRIMUS muestra que alcanzó el límite y no inicia más llamadas.

Resultado: ______  Palabras entregadas: ______

## Caso 15 — detener solo la respuesta

1. Configurar 100 palabras por entrega y 1.200 palabras como máximo.
2. Pedir una explicación muy extensa.
3. Cuando aparezca la primera entrega y el estado de continuación, pulsar **Detener respuesta**.

**Resultado esperado:** la generación se interrumpe, se conserva y guarda lo que ya se entregó, el modelo permanece cargado y se puede enviar una nueva pregunta sin reiniciar PRIMUS.

Resultado: ______  Observaciones: ______________________________

## Caso 16 — límites persistentes

1. Configurar 250 palabras por entrega y 900 palabras totales.
2. Cerrar y volver a abrir PRIMUS.

**Resultado esperado:** ambos valores se restauran desde desktop.conf.

Resultado: ______

## Criterios para aceptar una versión estable

- [ ] Casos 01–04 superados en el PC de referencia.
- [ ] Casos 05–06: continuidad y persistencia confirmadas.
- [ ] Casos 07–10: configuración, cierre, modo offline y reinicio superados.
- [ ] Casos 11–12: errores controlados y desinstalación segura.
- [ ] Sin bloqueos, corrupción SQLite ni procesos llama-server huérfanos.
- [ ] Registrar RAM máxima, tiempo de carga y tiempo de respuesta.

**Importante:** CI verifica compilación, instalador y smoke tests. No sustituye la ejecución real del modelo en el equipo de referencia.

CI can run the full GGUF inference job on demand: the workflow_dispatch input `run_qwen_inference` enables it, or a push commit message containing `[qwen-inference]` triggers the same test once.
