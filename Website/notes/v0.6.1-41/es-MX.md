OpenArc 0.6.1 mantiene el video a la vista cuando sales de la ventana, vuelve a ejecutar extensiones Manifest V2 y te permite elegir una edición en Windows y Linux.

## En todas las computadoras

- Sal de la ventana mientras se reproduce un video y el video pasa a Imagen en imagen. Cuando vuelves, regresa a su pestaña. Una opción en Avanzado lo desactiva.
- El botón Volver a la pestaña de Imagen en imagen ahora trae la ventana de OpenArc al frente.
- Las extensiones Manifest V2 siguen funcionando, incluida la versión completa de uBlock Origin.
- Los paneles laterales de extensiones que cambian de una pestaña a otra vuelven a abrirse, y las ventanas emergentes que se cierran solas ahora desaparecen. Las extensiones fijadas y los botones de la barra de herramientas comparten la misma forma y el mismo efecto al pasar el cursor.
- Los agentes pueden iniciar sesión con las credenciales de tu 1Password. Para las contraseñas guardadas en OpenArc, confirmas una vez al día por cada agente.
- Las pestañas en segundo plano con gráficos 3D liberan su memoria de video.
- Los íconos de los sitios permanecen en la barra lateral cuando se corta la conexión.
- Las letras con trazo descendente, como la g y la y, ya no se cortan en las etiquetas ni en los campos de texto.
- Revisamos la interfaz en 46 idiomas, corregimos términos erróneos y tradujimos lo que seguía en inglés.

## Mac

- Usa las llaves de acceso del llavero de iCloud y de 1Password a través de la ventana de Google Chrome. OpenArc ofrece primero su propia llave de acceso. La opción está activada si Google Chrome está instalado.
- Las Mac con chip de Apple y las Mac con Intel ahora tienen descargas separadas, cada una de aproximadamente la mitad del tamaño. Sigue disponible una imagen de disco universal, y las actualizaciones eligen la versión correcta para tu Mac.
- Instala con Homebrew: `brew install levochkaa/tap/openarc`.

## Windows y Linux

- Elige una edición en Configuración ▸ General. La predeterminada solo trae el motor de Chrome y su descarga es más pequeña. La edición Completa agrega Ladybird. Otras dos ediciones traen solo Ladybird o solo la vista web del sistema.
- Las instalaciones de Windows y AppImage anteriores a esta versión siguen en la edición Completa. El paquete `openarc` para apt y dnf ya no incluye Ladybird: instala `openarc-full` para conservarlo.

## Linux

- En Linux, también puedes instalar OpenArc con Flatpak, Nix o el PKGBUILD de Arch.
- La importación encuentra las nuevas carpetas de perfil de Firefox y LibreWolf en Linux.
