# Horizon dsOverlay: guía detallada

*[Read in English](DETAILS.md)*

Cómo funciona cada parte por dentro, todas las opciones y las variables de depuración. Para empezar, mira el [README](../README.md).

Un solo ejecutable (Rust + egui) que añade funciones a Discord **sin tocar el cliente**:
no inyecta código, no es un self-bot y no usa tu token. Esas tres cosas van contra los ToS
y pueden costarte la cuenta.

- **Overlay**: capa transparente pegada a la ventana de Discord que deja pasar los clics.
  Está justo encima de Discord en el orden de ventanas, así que se ve aunque Discord no tenga
  el foco, y si pones otra ventana delante de Discord también queda delante del overlay.
- **Panel de control**: ventana aparte con todas las opciones. El *Inicio* enseña tu perfil
  (el de la cuenta con la que has entrado en Discord, por el nombre de su panel de abajo a la
  izquierda; con varias cuentas no se fía de la caché más reciente, y con el botón de la cuenta,
  encima del perfil, puedes elegir a mano cuál enseñar o dejarlo en «Automática»)
  como lo pinta Discord (banner, avatar con marco, efecto de perfil, nombre con su estilo,
  etiqueta de servidor, insignias, biografía con sus emojis y placa de nombre) y los datos de
  tu cuenta: amigos y servidores con su límite (1000 amigos; 100 servidores, 200 con Nitro),
  solicitudes, bloqueados, Nitro y mejoras desde cuándo, fecha de creación, colección,
  conexiones y si tienes la verificación en dos pasos. El efecto de perfil se ve una sola vez
  al entrar en *Inicio*, con todas sus capas a la vez (Discord repite el fondo y saca las demás
  en alguna vuelta: aquí van juntas en la primera), y luego queda la tarjeta limpia. Se ven seis
  insignias y «+N» enseña el resto. El nombre lleva su estilo de Discord: la fuente (Discord usa
  fuentes libres con otro nombre, como Playpen Sans para «Monkey Bars»; se descarga el TTF de
  Google Fonts una vez y se guarda en `fonts\`; las tres que no son libres salen con la fuente
  normal) y el efecto (liso, degradado, neón, cómic, relieve, brillo, prisma o gominola). Los
  emojis del nombre y la biografía se pintan con Twemoji, los dibujos que usa Discord. Todo sale
  de la caché local de Discord; el correo y el teléfono no se leen.
- **Bandeja del sistema**: clic izquierdo abre el panel.
- **Tu aplicación de Discord** (opcional): Rich Presence, voz con colores de rol y comandos en cualquier DM.
- **Juego simulado**: Discord enseña «Jugando a …» con el juego que elijas por su ID (o buscándolo por nombre en la lista de juegos que Discord detecta). Dos modos: *Solo en el perfil* (Rich Presence con el ID del juego; sale en el perfil pero no cuenta como jugado) y *Detectado de verdad* (Horizon se abre a sí mismo con el nombre del ejecutable del juego, en `games\<id>\…`, con una ventana de 1 px fuera de la pantalla, porque Discord solo detecta juegos con ventana; cuenta para la racha y el tiempo jugado). La copia se cierra sola cuando Horizon se cierra, aunque sea a la fuerza. La lista (13 MB) se baja una vez y se guarda recortada en `games2.json` una semana. Usarlo para las misiones de Discord va contra sus normas.
- **Idiomas**: español, inglés, portugués, francés, alemán, italiano, japonés, chino simplificado, coreano y ruso. El chino carga la fuente Microsoft YaHei de Windows solo cuando es el idioma activo. Por defecto sigue el idioma de Windows; se cambia en *Ajustes → Idioma* y se aplica al momento.

## Uso

```
target\release\HorizonDsOverlay.exe
```

| Atajo | Acción |
|---|---|
| `Ctrl+Shift+P` | Abrir el panel |
| `Ctrl+K` (en el panel) | Buscar un ajuste: flechas para moverte, Intro para ir, Esc para cerrar |
| `Ctrl+Shift+O` | Colocar los widgets del overlay (y salir) |
| `Ctrl+Shift+H` | Ocultar o mostrar el overlay |
| `Alt` sobre un nombre | Tarjeta de usuario |
| `Alt` sobre un mensaje | Traducir, copiar texto y ver los datos |
| `Esc` | Cerrar un popup del overlay |

Cerrar el panel no cierra la app, que sigue en la bandeja. Para salir: bandeja → *Salir*, o *Ajustes → Salir*.

El panel lleva su propia barra de título: el logo y la sección abierta a la izquierda, se
arrastra desde cualquier hueco (doble clic: maximizar) y tiene minimizar, maximizar y cerrar.
Se cambia de tamaño desde los bordes, y conserva las esquinas redondeadas y la sombra de
Windows 11.

**Avisos.** Salen arriba, encima de Discord, aunque Discord no tenga el foco (por ejemplo, si
está en la otra pantalla). Solo si la ventana que usas tapa al menos la mitad de Discord, o
Discord está minimizado, el aviso sale en una franja arriba de la pantalla principal; antes
eso pasaba siempre que Discord no tenía el foco y, mientras duraba el aviso, desaparecía todo
lo pintado encima de Discord.

## Primeros pasos: la aplicación de Discord

La pestaña **Aplicación de Discord** es un asistente de cinco pasos que comprueba cada dato
con Discord en cuanto lo pegas:

1. Crea la aplicación en el Developer Portal (botón directo).
2. Pega el **Application ID**: se comprueba y aparece el nombre de tu aplicación.
3. Pega el **Client Secret** (se valida y se guarda cifrado con DPAPI) y añade `http://localhost` en OAuth2 → Redirects.
4. **Autoriza la voz** en la ventana que abre Discord.
5. Opcional: pega el **token del bot** para los comandos. Se valida, y si la aplicación no
   tiene activado *User Install* se activa solo.

Con los pasos 1 y 2 ya funciona Rich Presence; con 1 a 4, la voz con colores de rol; con el 5, los comandos.

## Funciones tipo Vencord, encima de Discord

El cliente nativo **Discord 2.0** expone su interfaz a la **API de accesibilidad de Windows**
(UI Automation, la misma que usan los lectores de pantalla). Horizon la lee y dibuja encima.
Todo se activa y se ajusta en la pestaña **Plugins**, que tiene buscador (también por el
nombre del plugin de Vencord) y filtro de activados y apagados.

| Plugin de Vencord | En Horizon |
|---|---|
| RoleColorEverywhere | Nombres de los canales de voz de la barra lateral con el color de su rol, aunque no estés dentro. Es el nombre de Discord recoloreado píxel a píxel: conserva su fuente, los estilos de nombre, las letras especiales y los emojis. El nombre de quien habla (blanco, en negrita) se recolorea entero: los bordes de color del suavizado de Windows ya no se confunden con un emoji |
| MessageLogger | «Mensaje borrado» en el hueco donde estaba el mensaje y «ver original» en los editados; un clic abre los detalles (el texto con sus enlaces y, debajo, las vistas previas de esos enlaces, imágenes y GIF, como en Discord), con *Borrar del registro* (pide confirmación). En la pestaña *Registro* del panel se borran entradas sueltas o las que marques, también con confirmación. Solo se borran de Horizon: Discord no cambia |
| ShowHiddenChannels | Fila «Canales ocultos» encima de la lista de canales del servidor abierto, con cuántos hay y, si hay gente en alguno de voz, cuántos. Un clic despliega los canales por categoría, con su tema y quién está en los de voz, como en Discord (avatar, color de rol, micro y audio); un clic en alguien abre su perfil en Discord. Con muchos canales, la lista tiene una barra de scroll fina siempre visible en el borde derecho del cuadro |
| (propio) Voz al pasar por un servidor | Al pasar el ratón por un servidor de la barra, una tarjeta pequeña con las caras de quien está en voz (altavoz) y, aparte, de quien está en canales de voz ocultos (candado); seis caras y «+N» si hay más. Sale debajo del tooltip de Discord. Se pregunta al RPC local por hasta 30 canales de voz de ese servidor, así que necesita la voz conectada. Activado por defecto |
| (propio) Registro de canales | En *Canales ocultos → Registro de canales*. Horizon guarda el nombre, la categoría, el tema y el tipo de cada canal que llega a tu cliente, también de los ocultos, y si alguna vez tuviste acceso. Si Discord deja de mandar el nombre de un canal oculto (llega como `__hidden__` o `___hidden___`, según la versión), en la fila de canales ocultos y en el panel sale el recordado, marcado como tal. El registro muestra los canales que ya no llegan a tu cliente (borrados o sin acceso) y los renombrados, con sus nombres anteriores y las fechas. Con varias cuentas, solo la caché que Discord ha escrito más recientemente cambia lo ya registrado: la de una cuenta que no usas tiene nombres atrasados. Se actualiza al abrir Horizon y, si la caché cambia, cada 2 minutos (medido: ~350 ms con 17.000 canales, en segundo plano) |
| AlwaysAnimate | Avatares, marcos de perfil e iconos de servidor animados todo el tiempo, no solo al pasar el ratón. Se elige por separado: el tuyo, los de los demás y los iconos de servidor. También en la vista de llamada (las fichas de cada persona y de lo que se comparte), con fondo liso o en degradado |
| CallTimer | Tiempo que llevas en la llamada, en el widget de voz |
| VcNarrator | Una voz de Windows dice quién entra, sale o se silencia en tu canal; frases, volumen y velocidad configurables |
| VolumeBooster | Sube a cualquiera de tu canal de voz hasta el 1000 %, desde Plugins o con clic derecho sobre esa persona en Discord (sale una tarjeta de Horizon junto al menú). Hasta el 200 % usa el volumen por persona de Discord (RPC, necesita el permiso `rpc.voice.write`, que Discord pide una vez); por encima, Horizon captura el audio de Discord y lo vuelve a reproducir más fuerte por la salida predeterminada, así que conviene usar cascos. Al apagarlo o salir del canal, cada persona vuelve a su volumen de Discord |
| (propio, en Apariencia) Transiciones de canal | Al cambiar de canal o de servidor, una animación corta sobre la zona del chat (prisma, persianas, telón, destello o fundido) y una tarjeta con el servidor y el canal. Estilo, duración, intensidad y color configurables; respeta las animaciones de Windows |
| (propio) Apariencia | Pestaña propia: temas de color (Horizon, Aurora, Sakura, Ámbar, Violeta o dos colores propios) para el panel y todo lo que se pinta encima; marco de la ventana (línea, resplandor o en movimiento, con los bordes suavizados) con el radio que quieras y eligiendo qué esquinas se redondean (por ejemplo solo las de abajo, para una pantalla con esas esquinas redondas); onda en rombo al hacer clic; nombres de voz en degradado; velo de color sobre Discord |
| (propio, en Apariencia) Al escribir y enviar | Efectos en el cuadro de mensaje de Discord. Al escribir, en el cursor de texto con cada tecla: chispas, un rombo que sube o una estela de luz bajo lo último escrito. Al enviar: un rombo que sale disparado hacia el chat (despegue), un estallido de rombos y chispas o un reflejo que cruza el cuadro. Además, un borde en la caja del mensaje mientras tiene el foco (línea, resplandor o en movimiento). Degradado del tema, uno propio o color liso, y tamaño. Vista previa con «Probar». Los efectos se ajustan a la caja que pinta Discord: la zona de texto y los botones de su fila (adjuntar, regalo, GIF, stickers, emojis). Se lee con la accesibilidad de Windows qué cuadro tiene el foco, cuántas letras tiene y dónde acaba lo escrito: Discord no da esa posición por accesibilidad, así que se busca en la imagen de su ventana (Windows Graphics Capture, solo Discord, solo mientras el cuadro tiene el foco y sin guardar nada: la última línea con letras y, en ella, lo más a la derecha). Se mira cada 30 ms, solo con Discord delante y algún efecto activo. Del teclado solo se mira si Intro está pulsado, para distinguir «enviado» de «borrado». El texto no se guarda: solo su longitud. Sin efectos si Windows tiene las animaciones apagadas |
| (propio, en Apariencia) Ambiente y ratón | Nieve (copos que caen y se mecen, los cercanos más grandes) o estrellas (rombos diminutos que titilan y suben despacio) sobre Discord, con la cantidad que quieras; y una estela detrás del ratón dentro de Discord (rombos o cometa), con los colores del tema. Vista previa en el panel. El ambiente se pinta ~30 veces por segundo solo con Discord a la vista; nada de esto se ve con las animaciones de Windows apagadas |
| (propio, en Apariencia) Cursor en Discord | Desactivado por defecto. Un cursor descargado (`.cur` o `.ani`, animados incluidos) para la flecha normal, la mano de enlaces y botones y la barra de texto, con vista previa. Windows no deja cambiar el cursor de una sola ventana de otro programa: se cambia el del sistema solo mientras el ratón está encima de Discord y, al salir, se vuelve a cargar tu esquema de cursores de Windows tal cual. Discord no se toca. El archivo elegido se copia a la carpeta de datos (`cursors`); si Horizon se cierra de golpe con el cursor cambiado, se devuelve al abrirlo otra vez |
| (propio, página propia) Isla | Desactivada por defecto. Una pieza arriba o abajo de Discord, como el notch de un Mac, con vista previa en vivo en su página. **Estilo:** forma Mac (pegada al borde con las esquinas de fuera curvadas), pastilla, tarjeta o dividida (el icono en una burbuja aparte); relleno negro, tema oscurecido, un color o degradado, con opacidad (el texto pasa a oscuro solo con rellenos claros); borde de línea, resplandor o en movimiento con los colores del tema, propios o uno liso; tamaño del 80 al 140 %. **Posición:** arriba o abajo, a la izquierda, en el centro o a la derecha, con desplazamiento, separación del borde e icono a cualquiera de los dos lados. **Icono:** logo de Horizon, rombo, imagen propia (PNG, GIF o APNG, también animados) o ninguno. **Recogida:** dos huecos a elegir entre servidor o conversación (del título de la ventana), hora, fecha, música, CPU y RAM, temporizador o avisos sin leer (el número que Discord pone en su título); un hueco sin nada que enseñar desaparece. En llamada puede cambiar el icono por barras que se mueven solo cuando alguien habla, y el lado por el tiempo de llamada; con música sonando, el centro por la canción y el icono por su portada. **Abierta** (al dejar el ratón encima un momento): hora y fecha, canal, avisos sin leer, quién está en tu llamada y quién habla, música (portada, progreso y botones de anterior, pausa y siguiente), CPU y RAM, y el temporizador, cada parte opcional. **Avisos:** pueden salir dentro de la isla en vez de en la pila de arriba. La música se lee de los controles de medios de Windows (los mismos que salen junto al volumen) y solo mientras la isla la enseña; los botones usan esos mismos controles. La isla solo recibe clics mientras está abierta con los botones de la música. Sin las animaciones de Windows cambia de tamaño sin transición y el borde se queda quieto |
| (propio, en Apariencia) Marca de Horizon | Tu texto (por defecto «Horizon») con el logo en la barra de título de Discord, junto a las flechas, para ver siempre que el overlay está activo. Por defecto en degradado con los colores del tema; también degradado propio (con Invertir) o color liso, en negrita o no, con o sin logo, y el degradado puede moverse despacio. Un clic abre el panel. Se puede apagar |
| (propio, en Apariencia) Icono del botón de inicio | Sustituye el logo de Discord de arriba a la izquierda por el de Horizon (por defecto) o por una imagen tuya (PNG, GIF o APNG, animada si lo es), con la misma superelipse que usa Discord para que no asomen sus esquinas. El botón sigue funcionando; el número rojo de avisos de Discord se repinta encima. Se puede apagar. Aparte, un *reborde* alrededor del botón (con tu icono o con el de Discord) con los estilos del marco: línea, resplandor o en movimiento (los colores dan la vuelta cada 4 s; quieto si Windows tiene las animaciones apagadas), en el degradado del tema, uno propio o un color liso, y con el grosor que quieras |
| FriendsSince, MemberSince, ShowMeYourName, MutualServers | Tarjeta con `Alt` sobre un nombre: @usuario, cuenta creada, en el servidor desde, amigos desde, roles con color, servidores en común y borrados registrados |
| Translate, ViewRaw, CopyText | Barra con `Alt` sobre un mensaje: Traducir, Copiar texto y Datos (JSON de la caché). En la traducción se puede elegir otro idioma para ese mensaje (español, inglés, portugués, francés, alemán, italiano, neerlandés, polaco, turco, ruso, japonés, coreano, chino y árabe) sin cambiar el de Ajustes |
| RelationshipNotifier | Avisos y pestaña *Amigos*: amistades, solicitudes, bloqueos, servidores, grupos y cambios de nombre |

El overlay solo captura el ratón cuando el cursor está encima de una marca, y al hacer clic
le devuelve el foco a la ventana que lo tenía.

**Rapidez** (*Overlay y widgets*). Cada lectura del árbol tarda unos 40 ms. Horizon vigila el
título de la ventana de Discord cada 16 ms y los clics dentro de ella: en cuanto cambias de
canal o haces clic, lee de inmediato y sigue en ráfaga casi un segundo. Fuera de eso espera más
cuanto menos uses Discord:

| Modo | Ráfaga | Usando Discord | Sin tocarlo | Discord detrás |
|---|---|---|---|---|
| Rápido | 16 ms | 40 ms | 200 ms | 500 ms |
| Equilibrado | 60 ms | 110 ms | 350 ms | 800 ms |
| Ahorro | 180 ms | 300 ms | 700 ms | 1,3 s |

**Seguimiento ultrarrápido** (activado por defecto). Mientras desplazas una lista, Discord solo
pone al día la posición de sus elementos en el árbol de accesibilidad cada ~150 ms: preguntar
más a menudo no daba posiciones nuevas, y las fotos y marcas bajaban a tirones. Por eso Horizon
mira la propia imagen de la ventana de Discord con Windows Graphics Capture (solo esa ventana,
sin el overlay; sin el marco amarillo de captura en Windows 11). En cada fotograma que pinta
Discord compara tres tiras verticales de 40 px de cada lista con scroll (chat, canales,
miembros, MDs, servidores) con las de un fotograma de referencia y calcula cuántos píxeles se
ha movido el contenido; todo lo de esa lista se mueve exactamente eso. Medido: ~1,2 ms por
fotograma con varias listas. Comparar con una referencia fija, y no con el fotograma anterior,
evita que se acumulen errores en un desplazamiento largo. Un cambio que no es desplazamiento
(otro canal, una fila resaltada, un GIF dentro del chat) no se toma por uno.

Las lecturas de la interfaz hechas mientras una lista se mueve traen posiciones con retraso:
para esa lista se siguen usando las anteriores (que ya se mueven con la imagen) hasta que lleva
250 ms quieta, y entonces se pide una lectura nueva. Las filas que entran en la vista durante
el desplazamiento muestran lo que pinta Discord y reciben su foto animada al parar. Las
imágenes se leen y se descartan: no se guardan en ningún sitio. Si Windows no deja capturar la
ventana, Horizon vuelve al método anterior: con Discord delante pregunta cada 1-2 ms por la
posición de hasta cuatro elementos ya leídos de cada lista (~0,2 ms cada consulta).

**Lo que flota encima.** Perfiles, menús, tooltips y listas de autocompletado de Discord (sus
roles `dialog`, `menu`, `tooltip`, `listbox` en la accesibilidad) tapan al overlay: un avatar,
nombre o marca que se cruce con ellos no se pinta. El panel de tu cuenta (abajo a la izquierda)
flota sobre la lista de canales o de MDs: lo que se pinta en esas listas se corta donde empieza.
Las fotos animadas solo se ponen en las listas (miembros, MDs) y en el chat; fuera de ellas hay
imágenes con nombre que no son avatares (un emoji de un estado, por ejemplo) y no se tocan.

**Gente en canales de voz ocultos.** Discord no guarda en la caché quién está en voz, así que
Horizon lo pregunta por el RPC local (`GET_CHANNEL`, cada 8 s y solo por los canales de voz
ocultos del servidor que tienes abierto). Necesita la voz autorizada (paso 4). Si Discord no
responde por un canal, la lista lo dice en vez de mostrar un cero.

**Nombres de los canales ocultos.** Discord ya no los envía: en tu caché llegan como
`__hidden__` (y las categorías ocultas igual). Horizon los muestra por tipo («Canal de voz
oculto», «Canal de texto oculto»…) en cursiva, en el orden en que los pone Discord.

**Animar siempre: cómo y límites.** Solo se anima lo que ya es animado en Discord (avatares
GIF, marcos APNG). El marco se pinta encima del avatar, con un hueco para que se siga viendo
el estado de Discord. En la lista de miembros, la de mensajes directos, el chat y tu panel,
con fondo liso, Horizon tapa el
avatar y el marco fijos de Discord y pinta los suyos; con una placa de nombre detrás no puede
taparlos sin borrarla, así que pone el marco fijo encima del avatar animado. Una fila con el
ratón encima se deja a Discord, que la anima a su manera. Cuando hablas en un canal de voz, el
avatar animado se encoge un poco para que se vea alrededor el círculo verde de Discord.

**Colores de rol: cómo.** Horizon copia la barra lateral tal como la pinta Discord (con
`PrintWindow`, sin el overlay encima; ~10 ms, cuando cambian los nombres, la fila bajo el
cursor o quién habla, y una vez por segundo) y cambia solo los píxeles del texto, canal a canal
para respetar ClearType. Cada píxel parte del de Discord, así que con un tema en degradado el
fondo sigue siendo el suyo. Los emojis e iconos se quedan con sus colores, y lo que va después
del nombre tras un hueco (insignias) no se toca. Un nombre que ya tiene su propio color no se
recolorea.

Discord pinta en blanco y en negrita el nombre de quien está hablando, y en gris el de los
demás. Horizon guarda las dos versiones de cada nombre y, con la voz conectada (paso 4), pinta
la que corresponde en cada momento según el RPC; antes se quedaba la de la última captura y,
al hablar, asomaban los bordes blancos de la negrita. Mientras falta una de las dos versiones,
ese nombre se deja como lo pinta Discord y se pide una captura.

## Detección: de dónde salen los datos

La pestaña **Detección** muestra el estado de cada fuente y qué se avisa.

- **Caché local de Discord**. Discord 2.0 guarda una base SQLite por cuenta. Horizon busca en
  `%LOCALAPPDATA%` cualquier carpeta de Discord con `store` (desde la versión 2.0.101652 está en
  `Discord-PhoenixData\store\<cuenta>\cache.sqlite`; antes en `Discord\phoenix\store`) y también en
  `%ProgramData%\<usuario>`, donde Discord se instala en algunos equipos. Si hay varias copias de
  una cuenta, usa la que Discord ha escrito más recientemente, y sigue buscando si la mueve. La abre en solo lectura y solo cuando Discord escribe algo
  nuevo (`PRAGMA data_version`).
- **Pantalla**. Además de saber dónde pintar, confirma borrados: si un mensaje desaparece de la
  caché sin que esté claro si se borró o solo se limpió la caché, Horizon espera unos segundos a
  ver si desaparece también del chat (*Confirmar con la pantalla*).
- **RPC local de Discord**. La conexión oficial que usan StreamKit y OBS, para saber quién habla en tu canal.

**Dónde se registran los mensajes** (*Detección → Mensajes*): en todas partes, solo en los
servidores y MDs de una lista, o en todos menos esos. La lista se marca con casillas: los
servidores salen con su icono en el mismo orden y con las mismas carpetas que tu barra de Discord
(leído de tus ajustes guardados en la caché), y los MDs con su avatar, del más reciente al más
antiguo; hay un buscador por nombre. Incluye los de todas tus cuentas. Lo que queda fuera no se
guarda, no avisa y no se marca en el chat.

**Por qué no hay un proxy de red.** Para ver el tráfico de Discord habría que descifrar su TLS
instalando un certificado raíz propio en Windows. Eso expone tu token y cualquier otra web
cifrada a un programa local, y para Discord es indistinguible de un ataque. La caché y la
pantalla dan los mismos datos (mensajes, amistades, servidores) sin ese riesgo y sin tocar ni un paquete.

Limitación: igual que en Vencord, el registro solo ve los mensajes que tu cliente tiene
cargados (canales que abres y DMs).

## Otras funciones

**Widgets** (se activan por separado y se colocan con `Ctrl+Shift+O`): voz, registro en vivo,
avisos, reloj, CPU/RAM, estado, snippets (un clic los pega en el chat), temporizador y notas.
*Lo que suena* enseña la canción de Windows (Spotify, navegador…) y, en modo edición, botones para
pausar y cambiar. *Hora en el mundo* enseña hasta 6 zonas horarias de Windows, con su horario de
verano; cada una lleva el nombre que quieras.

**Menú.** Las pestañas van por grupos (Actividad, Personalizar, Herramientas, Avanzado); al pasar
el ratón por una sale qué hay dentro. `Ctrl+K` o «Buscar ajustes» encuentra un ajuste por palabras
en español o en inglés y abre su pestaña o su plugin. Inicio tiene ocho accesos rápidos, y la
primera vez sale una guía de cuatro pasos que termina eligiendo el fondo del panel.

**Fondo del panel** (Apariencia): azul noche, medianoche, grafito o claro. El texto de los botones
pasa a blanco o negro según cuál se lea mejor sobre el acento, y el acento se oscurece en el fondo
claro si hace falta para que se lea. Con «Cambiar solo según la hora», el panel es claro de día y
el fondo elegido de noche (si eliges Claro, de noche se usa Azul noche); las dos horas se eligen.

**Efectos nuevos** (Apariencia → Ambiente y ratón): luciérnagas y pétalos, y «Quién habla, con
brillo», dos anillos que laten alrededor del avatar de quien habla en la lista de voz (necesita la
voz conectada).

**Llamadas** (pestaña propia): con la voz conectada, guarda cada llamada de 15 segundos o más:
canal, servidor, hora, duración y quién estuvo. Enseña la llamada actual, las llamadas y el tiempo
de los últimos 7 días, con quién pasas más rato y el historial por días. Se guarda en `calls.jsonl`.

**Estadísticas** (pestaña propia): cuenta los mensajes nuevos de los canales que Discord carga, a
partir de la caché que Discord guarda en tu PC. Arriba, «Tu semana»: mensajes (los tuyos aparte),
tiempo y número de llamadas de los últimos 7 días, tu día más activo, tu hora favorita y con quién
pasaste más tiempo en llamada. Debajo, un gráfico de los últimos 30 días, «Tu año en mensajes» (un
cuadro por día del último año, más intenso cuantos más mensajes), a qué hora escribes y los
servidores y personas con más mensajes. Una vez por semana, al poco de abrir Horizon, sale un aviso
con el resumen. Se guarda en `stats.json`; el botón de borrar pide un segundo clic.

**Avisos por palabras** (plugin): un aviso cuando un mensaje nuevo dice una de tus palabras o
frases, como palabra entera y sin distinguir mayúsculas ni tildes. No avisa de tus mensajes ni de
los que tienen más de 10 minutos, y puede ignorar los bots. Los 5 últimos salen en el plugin.

**Mensajes** (pestaña propia, con dos partes):
- *Menciones*: cuando alguien te menciona o responde a un mensaje tuyo (y, si quieres, @everyone y
  @here) en un canal que Discord carga. Sale un aviso si el mensaje es de hace menos de 10 minutos,
  y el menú enseña cuántas hay sin leer. Cada una tiene «Abrir en Discord». Se guardan las 300 más
  nuevas en `mentions.json`.
- *Buscar*: busca por palabras (al principio de palabra, sin distinguir mayúsculas ni tildes), por
  persona y por canal o servidor en los mensajes que Discord tiene ahora en su caché, que son sobre
  todo los de los canales y DMs abiertos hace poco. Resalta lo encontrado y enseña los 60 más nuevos.

**Concentración** (Overlay y widgets): un temporizador Pomodoro (25 y 5 minutos por defecto). Se
empieza, pausa o para en el panel, en el icono de la bandeja o en el widget en modo edición. Al
acabar cada parte sale un aviso, y mientras te concentras los demás avisos se callan si quieres.

**No molestar** (Overlay y widgets): los avisos de Horizon no salen encima de Discord (quedan en el
registro de Detección) por horario, mientras la ventana de delante ocupa todo su monitor (un juego o
un vídeo; no cuenta Discord), con un juego DirectX a pantalla completa o en modo presentación de
Windows. Al terminar, un aviso dice cuántos se callaron. No cambia tu estado de Discord.

**Emojis y stickers** (pestaña propia):
- Eliges un servidor de la lista (mismo orden e iconos que tu barra) y ves sus emojis y stickers
  en una cuadrícula; un clic marca o desmarca, con filtro por nombre.
- *Descargar*: baja los marcados (o todos) del CDN público de Discord a
  `Descargas\Horizon emojis\<servidor>`: PNG, GIF los animados y JSON los stickers vectoriales.
  Los nombres repetidos se numeran.
- *Copiar a otro servidor*: los sube **tu bot** (tu aplicación del Developer Portal), nunca tu
  cuenta. El bot tiene que estar en el servidor de destino con permiso para gestionar
  expresiones; el botón «Añadir el bot a un servidor» abre la invitación pidiendo solo ese
  permiso. Se suben de uno en uno, y si el servidor se queda sin huecos de emoji la copia se para
  y lo dice. Los stickers no se copian.
- Discord solo guarda en la caché la lista de emojis de algunos servidores. Si uno sale vacío, abre ese servidor en Discord y vuelve a elegirlo.

**Utilidades**:
- *Herramientas*: marcas de tiempo `<t:…>`, formato de texto, calculadora y traductor.
- *Enlaces*: al copiar un enlace quita rastreadores (`utm_*`, `si=`, `fbclid`, `igsh`) y cambia el
  dominio para que se incruste: X → fixupx, Instagram → ddinstagram, TikTok → tnktok, Reddit → rxddit, Bluesky → bskx.
- *Snippets*, *Guardados* y *Recordatorios*.

## Comandos (tu aplicación instalada en tu cuenta)

| Comando | Qué hace |
|---|---|
| `/timestamp` | Fecha que cada persona ve en su zona horaria (`en 2h`, `mañana 18:00`, `24/12 21:00`) |
| `/remind` | Recordatorio en el overlay y por DM |
| `/poll` | Encuesta nativa de Discord: pregunta, de 2 a 10 opciones (comas o `|`), duración en horas y voto múltiple |
| `/translate` | Traduce un texto a uno de 11 idiomas; solo para ti o, con *publico*, para todos |
| `/convert` | Unidades de longitud, masa, volumen, velocidad, datos, tiempo y temperatura, con autocompletado (en *a* solo salen las de la misma magnitud) |
| `/calc` | Calculadora (`+ - * / ^ %`, `sqrt`, `sin`, `log`, `pi`…) |
| `/roll`, `/choose`, `/coin` | Dados (`2d6+3`), elegir al azar y cara o cruz |
| `/text` | Los estilos de texto de Utilidades: spoilers, aLtErNaDo, ᴠᴇʀsᴀʟɪᴛᴀs, ancho, regionales, al revés, cita, código |
| `/snippet` | Envía uno de tus snippets, con autocompletado |
| `/fx` | Arregla un enlace para que se incruste |
| `/userinfo` y *Info de usuario* | Nombre, usuario, ID, fecha de creación de la cuenta, avatar y banner |
| `/avatar` y *Ver avatar* | Avatar y banner a resolución máxima |
| `/emoji` | La imagen de un emoji de servidor a 4096 px (GIF si es animado) |
| `/color` | Muestra un color |
| `/password` | Contraseña de 8 a 128 caracteres, sin letras que se confunden; solo la ves tú y no se guarda |
| *Traducir* | Traduce un mensaje (clic derecho → Apps) |
| *Ver en bruto* | El texto del mensaje con su formato Markdown sin aplicar, y los enlaces de sus adjuntos |
| *Arreglar enlaces* | Responde con los enlaces del mensaje ya arreglados |
| *Guardar mensaje* | Lo guarda en Utilidades → Guardados |
| *Recordar en 1h* | Te avisa de ese mensaje dentro de una hora |

Discord admite como mucho cinco comandos de menú contextual por tipo: los de mensaje están completos.

Los comandos solo responden mientras Horizon está abierto, porque el bot se ejecuta en tu PC.

## Idiomas

El texto en español es la clave: en el código se escribe `tr!("Texto")` (o `tr!("Hola {}", nombre)`),
y cada idioma es una tabla `src/i18n/<código>.txt` con una línea `clave<TAB>traducción` por texto.
Los comandos del bot salen en el idioma del Discord de cada persona (`name_localizations`).
Las fechas se escriben en cualquiera de los seis: «en 2h», «in 2h», «em 2h», «dans 2h», «tra 2h»,
«mañana 18:00», «tomorrow at 18:00», «morgen um 18:00»…

Para añadir o revisar un idioma, `HZ_I18N_DUMP=ruta cargo test dump_keys -- --ignored` escribe
todas las claves; `cargo test` falla si a una tabla le falta un texto, le sobra uno o cambia el
número de huecos `{}`.

## Datos

Todo se guarda en `%APPDATA%\Horizon dsOverlay` (si existía `%APPDATA%\DiscordOverlay`, se
renombra la primera vez). El Client Secret, el token del bot y la autorización de voz se
guardan cifrados con DPAPI: solo tu usuario de Windows puede descifrarlos. El registro de canales es `known_channels.json`, las llamadas `calls.jsonl`, las estadísticas `stats.json` y las menciones `mentions.json`. Las traducciones
se piden a Google Translate, y solo cuando tú las usas. Las fuentes de los estilos de nombre se
descargan de Google Fonts y los emojis de Twemoji (jsDelivr): solo el nombre de la fuente o el
código del emoji, nada de tu cuenta. La búsqueda de actualizaciones lee `version.txt` del
repositorio de GitHub y no envía nada tuyo.

## Compilar

```
cargo build --release
cargo test
```

Variables solo para depuración (build debug; en release no hacen nada):

| Variable | Efecto |
|---|---|
| `HZ_TAB=n` | Abre el panel en la pestaña n: 0 Inicio, 1 Mensajes, 2 Registro, 3 Amigos, 4 Canales ocultos, 5 Llamadas, 6 Estadísticas, 7 Plugins, 8 Apariencia, 9 Overlay y widgets, 10 Isla, 11 Comandos, 12 Emojis y stickers, 13 Utilidades, 14 Aplicación de Discord, 15 Rich Presence, 16 Juego simulado, 17 Detección, 18 Ajustes |
| `HZ_EMOJI_SRC=n` | En Emojis y stickers, elige el servidor n de la lista |
| `HZ_EMOJI_DL=ruta` | En Emojis y stickers, descarga una vez todo el servidor elegido a esa carpeta |
| `HZ_PLUGIN_OPEN=id` | Abre los ajustes de un plugin (`hidden`, `peek`, `logger`, `animate`, `tools`, `narrator`, `boost`, `words`, `links`) |
| `HZ_NO_GUIDE=1` | No enseña la guía de la primera vez |
| `HZ_PALETTE=texto` | Abre el buscador de ajustes con ese texto escrito |
| `HZ_MSG_SEARCH=texto` | Abre Mensajes → Buscar con ese texto escrito |
| `HZ_FOCUS_DEMO=1` | Empieza la concentración al abrir |

Con `HZ_DATA_DIR`, una compilación de depuración se abre aunque ya haya otro Horizon abierto (para probar sin cerrar el tuyo).
| `HZ_NO_PANEL=1` | No abre el panel |
| `HZ_PANEL_OFFSCREEN=1` | Abre el panel fuera de la pantalla y sin quitar el foco (para capturas) |
| `HZ_DATA_DIR=ruta` | Usa otra carpeta de datos |
| `HZ_UPDATE_BASE=url` | Lee `version.txt`, `HorizonDsOverlay-Setup.exe` y `HorizonDsOverlay-Portable.exe` de esa dirección (por ejemplo un `python -m http.server` local) en lugar de GitHub, y deja que una compilación de depuración se sustituya, para probar la actualización sin publicar nada |
| `HZ_UPDATE_AUTO=1` | Pulsa «Actualizar ahora» sola en cuanto encuentra una versión nueva (no en la copia que acaba de actualizarse) |
| `HZ_FAKE_MARKS=1` | Añade en memoria un borrado y una edición de prueba entre los mensajes visibles |
| `HZ_FAKE_HIDDEN=1` | Inventa dos canales ocultos (uno sin nombre y uno de voz con dos personas con avatares por defecto) en el servidor abierto. Con un número (`HZ_FAKE_HIDDEN=40`), esa cantidad de canales, también en un servidor que ya tenga (para ver la lista con scroll) |
| `HZ_HIDDEN_OPEN=1` | Despliega la lista de canales ocultos sin hacer clic |
| `HZ_LOG_POPUP=1` | Abre el primer «Mensaje borrado» visible sin hacer clic (`2`: también la confirmación de borrarlo) |
| `HZ_TRANSLATE_DEMO=texto` | Abre el popup de traducción con ese texto en el centro de Discord |
| `HZ_COMPOSER_DEMO=1` | Escribe y envía un mensaje de mentira en bucle en el cuadro de mensaje de Discord (o en uno inventado abajo si no hay), para ver los efectos al escribir y enviar |
| `HZ_COMPOSER_LOG=1` | Apunta en el registro qué tiene el foco, cuántas letras tiene el cuadro y dónde se ve el cursor (nunca el texto) |
| `HZ_ACCOUNT_LOG=1` | Apunta si se ha reconocido la cuenta abierta en Discord y si es la de la caché más reciente (sin nombres) |
| `HZ_FX_PREVIEW=1` | Repite sola la vista previa de los efectos al escribir y enviar (Apariencia) |
| `HZ_TRAIL_DEMO=1` | Dibuja en la vista previa de «Ambiente y ratón» la estela de un ratón de mentira que se mueve en ocho |
| `HZ_NOTCH_DEMO=compact\|toast\|open` | Solo en depuración. Enseña la isla aunque esté desactivada, en ese estado (con `toast` mete un aviso de prueba), y abre la vista previa de su página en ese estado, para capturarla |
| `HZ_LOG_CONFIRM=1` | En *Registro*, abre la confirmación de borrar la entrada más reciente |
| `HZ_PEEK_ROW=n` | Hace como si el cursor estuviera en la fila n de la barra de servidores |
| `HZ_FAKE_PEEK=1` | Pone gente de prueba (avatares por defecto de Discord) en la tarjeta de voz del servidor |
| `HZ_NAV_DEMO=1` | Lanza una transición de canal de prueba cada 5 s |
| `HZ_PROBE_ALL=1` | Pregunta por la gente de hasta 12 canales de voz ocultos de cualquier servidor |
| `HZ_PROBE_IDS=a,b` | Añade esos canales a la pregunta anterior |
| `HZ_SCROLL=px` | Baja la página del panel esos píxeles (para capturar secciones de abajo) |
| `HZ_STILL=1` | Solo en debug: los avatares, marcos y banners animados se quedan en su primer fotograma (capturas nítidas) |
| `HZ_PLUGIN_SEARCH=texto` | Escribe ese texto en el buscador de Plugins |
| `HZ_ULTRA_ANY=1` | El sondeo por accesibilidad funciona aunque Discord no esté delante |
| `HZ_SCROLL_LOG=1` | Escribe cada desplazamiento que detecta el seguimiento por imagen, con su coste |
| `HZ_ROLES=1` | Escribe en el registro cuántos elementos de cada rol ARIA ve en Discord |
| `HZ_SETUP_PREVIEW=pagina` | En el instalador (también en release): abre esa página (`welcome`, `installed`, `working`, `done`, `failed`, `uninstall`, `uninstalled`, `updated`) fuera de la pantalla y sin quitar el foco, para capturarla. No instala nada |
| `HZ_SETUP_LANG=código` | Idioma del instalador: `en`, `es`, `pt`, `fr`, `de`, `it`, `ja`, `zh`, `ko`, `ru` (por defecto inglés; también `--lang`) |
