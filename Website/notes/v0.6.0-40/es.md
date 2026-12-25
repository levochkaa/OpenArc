OpenArc 0.6.0 lleva el navegador de escritorio estable a Windows y Linux. La app para Mac comparte ahora con ambos su interfaz en Rust y GPUI.

## En todos los ordenadores

- Contrae un Espacio sin perder de vista la pestaña actual, aunque esté dentro de una carpeta. Arrastra una pestaña fijada debajo de Nueva pestaña para dejar de fijarla, incluso cuando la lista está vacía.
- Elige un tema durante la configuración inicial. Ajusta los colores en el mismo editor que usarás después en tu Espacio.
- Pasa el puntero por encima para previsualizar el Chat. En la vista previa puedes escribir, empezar una conversación o reabrir otra. Usa Cmd+B en el Mac o Ctrl+B en Windows y Linux para mantener el Chat abierto.
- Las pestañas que abre un agente aparecen juntas en la barra lateral. El asistente opcional usa pi 1.11.0.
- Encuentra Informar un problema en la barra de comandos. Tú decides si adjuntas un registro de diagnóstico de la sesión actual. El registro no incluye direcciones web.
- Hemos reducido el trabajo al cambiar de pestaña, en las animaciones de la barra lateral y en reposo. La tienda de extensiones ahora nombra a OpenArc en los botones de instalar y quitar.

## Mac

- La nueva interfaz conserva tu perfil, tus Espacios y tus pestañas. La descarga universal funciona en Apple silicon e Intel.
- Elige en Configuración cómo reproducir el vídeo protegido. La opción experimental FairPlay mantiene las páginas compatibles en Chromium con tus extensiones. WebKit está disponible como alternativa.
- Las solicitudes de las extensiones ahora mantienen visible su título, y la confirmación permanece en pantalla.
- Las ediciones con Ladybird incluyen Ladybird 2026.51.1.

## Windows

- Hay instaladores separados para x64 y Arm64.

## Linux

- OpenArc para x86_64 está disponible como AppImage, paquete Debian y RPM. Es compatible con X11 y con Wayland nativo.
- Usa `openarc serve` para ejecutar el navegador sin pantalla. Desde la línea de comandos puedes iniciar sesión, abrir páginas y descargar archivos.

## Pestañas, búsqueda y sincronización

- Con la sincronización desactivada, los perfiles nuevos conservan las pestañas hasta que las cierras. Los intervalos de archivado automático que ya tenías se quedan como los configuraste.
- Las búsquedas personalizadas en sitios se sincronizan entre los dispositivos de la misma cuenta. El catálogo añade arXiv, Apple Developer y Yelp.
- Al iniciar sesión se conserva el Espacio que ya tenías. Las carpetas abiertas o contraídas se mantienen igual en todos tus dispositivos.

