# EduVirtual Firmas 2.0 · Rust · alfa 1

Aplicación local para Windows x64. Versión experimental. Prueba primero con copias sin información sensible. La interoperabilidad con FirmaEC y el uso interactivo en Windows siguen pendientes de validación.

## Cómo firmar dos veces

1. Extrae el ZIP y abre EduFirma.exe. Agrega el PDF o arrástralo a la ventana.
2. Revisa la lista de firmas detectadas. Selecciona el P12 o PFX del primer firmante e ingresa la contraseña.
3. Elige página y posición con un clic. Pulsa **Firmar y guardar copia**. El original se conserva.
4. La copia con sufijo _EduFirma queda seleccionada. Confirma que se detecta la primera firma. Si abres el programa de nuevo, carga esa copia.
5. El segundo firmante selecciona su propio certificado e ingresa su contraseña. Elige otra zona libre y firma. Comprueba que figuran los dos nombres. Abre la última copia en un lector externo y verifica ambas firmas en FirmaEC.

Los contornos azules indican anotaciones ocupadas. La vista previa es orientativa y puede omitir la apariencia de algunos campos. El PDF incluye el sello de 205 × 56 puntos con nombre, fecha local, QR informativo y logo. La verificación se hace sobre el archivo digital, no sobre el QR. Puedes cargar varios documentos y firmarlos individualmente. La consulta de versiones abre GitHub.

## Alcance de la comprobación

La versión 0.6.6 bloqueaba firmas anteriores porque PDFsharp volvía a escribir el archivo. La rama experimental en C# tenía dos rutas con comprobaciones distintas. Esta versión utiliza una sola ruta en Rust con lopdf incremental, OpenSSL y la interfaz egui con Hayro.

Se comprueba el CMS separado de cada campo, sus rangos y su conservación tras guardar, además del prefijo binario completo. Se genera adbe.pkcs7.detached. La salida se escribe primero en un temporal y se conserva con nombre nuevo. No se guarda la contraseña. Se comprueba la vigencia local al firmar. No se establece la confianza del emisor, la revocación, la validez legal, la conformidad PAdES ni un sello de tiempo acreditado. No se determina si todos los cambios entre revisiones ajenas estaban autorizados.

Se rechazan permisos especiales, referencias de certificación, bloqueos, firmas ambiguas, cambios sin firmar al final, páginas rotadas, cifrado detectado y algunos formularios complejos. Algunos P12 antiguos y firmas de terceros pueden resultar incompatibles. No publiques certificados privados, claves, contraseñas ni PDF personales en GitHub.

## Compilación y verificación

Windows x64 con Rust estable, herramientas de C++ de Visual Studio y Perl para OpenSSL vendorizado. Ejecuta cargo build --release --locked desde el entorno de desarrollo de Visual Studio. El binario queda en target/release/edufirma.exe.

En Linux instala libssl-dev, pkg-config, OpenSSL, pdfsig de Poppler y PyMuPDF 1.26.6. Ejecuta cargo build --locked y python3 tools/verificar.py. El programa de consola recibe el PDF, la ruta del P12, la página desde 1 y las coordenadas x e y en puntos desde abajo a la izquierda. Lee la contraseña de la entrada estándar. Con solo el PDF enumera firmantes.

Las pruebas generan tres certificados autofirmados efímeros y dos variantes de PDF. Comprueban los prefijos, los campos, el resultado de pdfsig y el rechazo de alteraciones, solapamiento y una estructura de permisos simulada. No usan certificados reales ni sustituyen una prueba en FirmaEC.
