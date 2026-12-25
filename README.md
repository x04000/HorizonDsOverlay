<p align="center">
  <img src="docs/img/horizon-192.png" width="96" height="96" alt="Logo de Horizon">
</p>

<h1 align="center">Horizon dsOverlay</h1>

<p align="center">
  <b>Más Discord, sin tocar Discord.</b><br>
  Funciones tipo Vencord dibujadas encima de Discord para Windows, sin modificar el cliente.
</p>

<p align="center">
  <a href="https://github.com/x04000/HorizonDsOverlay/releases/latest"><b>Descargar</b></a> ·
  <a href="https://x04000.github.io/HorizonDsOverlay/">Web</a> ·
  <a href="README.en.md">English</a> ·
  <a href="https://ko-fi.com/x04000">Apoyar en Ko-fi</a>
</p>

<p align="center">
  <img src="docs/img/es/home.png" width="760" alt="Panel de Horizon, pestaña Inicio: tu perfil de Discord como lo pinta Discord">
</p>

## Qué es

Horizon dsOverlay es un programa para Windows que se pone encima de Discord para escritorio y le
añade funciones. Lee la interfaz de Discord con la API de accesibilidad de Windows (la misma que
usan los lectores de pantalla) y pinta una capa transparente encima. Los clics pasan a Discord
salvo en lo que dibuja Horizon.

**Lo que no hace**, a propósito, porque va contra las normas de Discord y puede costarte la cuenta:

- No inyecta código ni modifica el cliente de Discord.
- No es un self-bot y nunca usa el token de tu cuenta.
- No modifica ni descarta el tráfico de red.

Tus ajustes se quedan en tu PC (`%APPDATA%\Horizon dsOverlay`) y los secretos de tu bot van
cifrados con DPAPI de Windows.

## Funciones

### Una isla encima de Discord

<img src="docs/img/es/island.png" width="520" align="right" alt="Página de la isla con la vista previa de un aviso">

Una pieza arriba o abajo de la ventana, como el notch de un Mac, que crece cuando pasa algo:

- la música que suena en Windows, con portada, progreso y botones;
- tu llamada: quién está, quién habla y cuánto lleváis;
- avisos, hora, fecha, servidor y canal;
- forma Mac, pastilla, tarjeta o dividida, con tus colores y tu icono.

<br clear="right">

### Plugins tipo Vencord

<img src="docs/img/es/plugins.png" width="520" align="right" alt="Pestaña Plugins con el buscador">

- **Canales ocultos** del servidor abierto, con su tema y quién está en los de voz.
- **Mensajes borrados y editados**, marcados donde estaban en el chat.
- **Animar siempre** avatares, marcos de perfil e iconos de servidor.
- **Colores de rol** en los canales de voz de la barra lateral.
- **Alt** sobre un nombre para su tarjeta; sobre un mensaje para traducirlo o copiarlo.
- Avisos de amigos, narrador de voz, voz al pasar por un servidor y más.

<br clear="right">

### Apariencia

<img src="docs/img/es/appearance.png" width="520" align="right" alt="Pestaña Apariencia con los temas de color">

- Fondo del panel: azul noche, medianoche, grafito o claro, y si quieres claro de día y oscuro de noche solo.
- Temas: Horizon, Aurora, Sakura, Ámbar, Violeta o dos colores tuyos.
- Marco de la ventana, onda al hacer clic y transiciones al cambiar de canal.
- Chispas o estelas al escribir y un efecto al enviar.
- Nieve, estrellas, luciérnagas o pétalos, estela del ratón y tu propio cursor dentro de Discord.
- Un brillo que late alrededor de quien habla en la lista de voz.

<br clear="right">

### Tu actividad

- **Historial de llamadas**: con quién estuviste en cada canal de voz, cuándo y cuánto tiempo, y con quién pasas más rato.
- **Estadísticas**: mensajes por día de los últimos 30 días, a qué hora escribes, y los servidores y personas con más mensajes.
- **Avisos por palabras**: un aviso cuando un mensaje nuevo dice tu nombre, un juego o un tema que te interese.
- **Menciones**: una bandeja con las veces que te mencionan o te responden, con aviso y un botón para abrir el mensaje en Discord.
- **Buscador de mensajes**: busca por palabras, persona o canal en lo que Discord tiene guardado en tu PC.
- **Tu semana y tu año**: un resumen semanal (mensajes, llamadas, tu día más activo) y un mapa de calor del último año.

Todo sale de lo que Discord ya guarda en tu PC y se queda en tu PC.

### Juego simulado

<img src="docs/img/es/game.png" width="520" align="right" alt="Pestaña Juego simulado con VALORANT elegido">

Elige un juego que conozca Discord, por su ID o por su nombre.

- **Solo en el perfil**: enseña «Jugando a» con Rich Presence.
- **Detectado de verdad**: abre un programa vacío con el nombre del juego; cuenta para la racha y el tiempo jugado.

> [!WARNING]
> Usarlo para las misiones de Discord va contra sus normas: el riesgo para tu cuenta es tuyo.

<br clear="right">

### Y además

- **Menú fácil**: `Ctrl+K` busca cualquier ajuste, el menú va por grupos, Inicio tiene accesos rápidos y la primera vez sale una guía corta.
- **Concentración y no molestar**: un temporizador Pomodoro encima de Discord, y los avisos de Horizon se callan mientras te concentras, por horario o con un juego a pantalla completa.
- **Widgets**: voz, registro en vivo, lo que suena, hora en el mundo, concentración, reloj, CPU y RAM, temporizador, notas y snippets.
- **Comandos en cualquier DM** con tu propia aplicación de Discord: `/timestamp`, `/remind`, `/poll`, `/translate`, `/convert` y más.
- **Emojis y stickers**: descarga los de un servidor o cópialos a otro con tu bot.
- **Enlaces limpios**: al copiar un enlace se quitan los rastreadores y se cambia a un dominio que se incrusta.
- **10 idiomas**: español, inglés, portugués, francés, alemán, italiano, japonés, chino, coreano y ruso.

Todas las opciones, cómo funciona cada parte y sus límites están en la [guía detallada](docs/DETALLES.md) (también [en inglés](docs/DETAILS.md)).

## Instalar

1. Descarga `HorizonDsOverlay-Setup.exe` de [Releases](https://github.com/x04000/HorizonDsOverlay/releases/latest).
2. Ábrelo y elige el idioma arriba a la derecha (empieza en inglés). El instalador no está firmado, así que SmartScreen puede avisarte: «Más información» y luego «Ejecutar de todas formas».
3. Abre Discord y Horizon. `Ctrl+Shift+P` abre el panel; también está en la bandeja, junto al reloj.
4. Opcional: el asistente de *Inicio* te ayuda a crear tu aplicación de Discord, para los colores de rol en voz, Rich Presence y los comandos.

<p align="center">
  <img src="docs/img/es/setup-welcome.png" width="460" alt="Instalador de Horizon">
</p>

**Actualizar**: Horizon mira al abrirse (y cada 6 horas) si hay una versión nueva y te avisa. Un
clic en «Actualizar a …» (abajo en la barra lateral) o en «Actualizar ahora» (*Ajustes → Acerca
de*) lo hace todo: descarga la versión nueva, comprueba su huella SHA-256, cierra Horizon, lo
actualiza y lo vuelve a abrir. Funciona igual con la copia instalada (usa el instalador) y con el
portable (se cambia por el nuevo en su misma carpeta). Tus ajustes se conservan. La búsqueda se
puede desactivar en *Ajustes → Acerca de*.

**Desinstalar**: desde *Configuración de Windows → Aplicaciones → Horizon dsOverlay*, abriendo
`uninstall.exe` en la carpeta de Horizon, o abriendo otra vez el instalador, que muestra el botón
«Uninstall» si ya está instalado. Tus ajustes se conservan salvo que marques la casilla para
borrarlos.

**Requisitos**: Windows 10 u 11 y Discord para escritorio.

| Atajo | Acción |
|---|---|
| `Ctrl+Shift+P` | Abrir el panel |
| `Ctrl+Shift+O` | Colocar los widgets del overlay (y salir) |
| `Ctrl+Shift+H` | Ocultar o mostrar el overlay |
| `Alt` sobre un nombre | Tarjeta de usuario |
| `Alt` sobre un mensaje | Traducir, copiar y ver datos |

## Compilar

Hace falta [Rust](https://rustup.rs) con el compilador de MSVC.

```powershell
cargo build --release              # Horizon: target\release\HorizonDsOverlay.exe
cargo test                         # pruebas (incluye que no falte ninguna traducción)
.\scripts\build-installer.ps1      # instalador y portable en dist\
```

El instalador (`installer/`) es un programa aparte con Horizon dentro. Sin ventana:
`HorizonDsOverlay-Setup.exe --silent [--dir ruta] [--no-desktop]`, y para desinstalar
`uninstall.exe --silent [--wipe]`. Otros argumentos: `--lang es` (idioma) y
`--update --pid N --dir ruta` (lo usa Horizon para actualizarse: espera a que ese proceso se
cierre, instala encima y lo vuelve a abrir).

La web está en `docs/` y se publica con GitHub Pages (rama principal, carpeta `/docs`).

### Publicar una versión nueva

1. Sube el número en `Cargo.toml`, `installer/Cargo.toml`, `assets/app.rc`,
   `installer/setup.rc` y `installer/setup.manifest`.
2. Ejecuta `.\scripts\build-installer.ps1`. Deja en `dist\` `HorizonDsOverlay-Setup.exe` y
   `HorizonDsOverlay-Portable.exe`, y reescribe `version.txt` con la versión y la huella SHA-256
   de los dos.
3. Crea la Release en GitHub (etiqueta `vX.Y.Z`, marcada como *Latest*) y adjunta los dos
   archivos con esos nombres exactos: las copias instaladas descargan el instalador y las
   portables el `-Portable.exe`.
4. Después, sube `version.txt` a la rama `main`. Es lo que lee Horizon para avisar: si lo subes
   antes que la Release, la descarga no coincidiría con la huella y no se instalaría. No vuelvas
   a compilar entre medias: cada compilación cambia la huella.

## Apoyar

Horizon dsOverlay lo desarrolla **x04000**. Es gratis y lo seguirá siendo; si te resulta útil,
puedes apoyarlo en [Ko-fi](https://ko-fi.com/x04000).

## Licencia

[MIT](LICENSE). Proyecto no oficial, sin relación con Discord Inc. ni respaldado por ella.
