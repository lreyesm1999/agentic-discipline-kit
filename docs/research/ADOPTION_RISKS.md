# Riesgos de adopción

| Riesgo | Señal temprana | Respuesta medible |
| --- | --- | --- |
| La telemetría cambia el trabajo del agente | Hooks o un proxy son requisito de instalación | Verificar en un proyecto limpio que setup y la apertura del dashboard no modifican configuraciones de agentes, prompts ni archivos del proyecto. |
| Formato de agente inestable | Aparición de eventos incompatibles o campos omitidos | Fijar versión y usar fixtures anonimizados. Mostrar cobertura y dejar seguir al agente. |
| Confundir un precio API con una factura | Coste sin procedencia o vigencia de tarifas | Separar coste reportado, estimado y desconocido. Registrar fecha y proveedor. |
| Pérdida de privacidad | Conversaciones o rutas absolutas aparecen en exportaciones | Minimizar antes de persistir. Verificar con fixtures sintéticos y revisar la salida. |
| Sobrecarga | Latencia, uso local o volumen de datos anómalos | Ejecutar escenario de control y Observer sobre el mismo flujo y hardware. |
| Servicios innecesarios | La instalación requiere runtime adicional | Demostrar arranque desde binario nativo en máquinas limpias. |

Fuentes consultadas el 2026-12-04. Confianza alta en los mecanismos documentados y media en estos riesgos de adopción previstos. [TraceRoost](https://github.com/traceroost/core) · [TokenTelemetry](https://tokentelemetry.com/docs/) · [METR](https://metr.org/blog/2026-02-24-uplift-update/)
