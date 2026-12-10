# Concepto UX 2060: Cauce de Continuidades

## Alcance

Concepto para vibeOS en el iPhone 6: una pantalla vertical de **375 × 667 puntos** (750 × 1334 píxeles a 2×), Rust nativo y respuesta fluida en Apple A8. El diseño usa una sola escena; no divide la pantalla en paneles.

## Decisión del concurso

Tres diseñadores independientes compitieron en cinco rondas: propuesta propia, crítica cruzada, refinamiento a tamaño real, evaluación adversarial y pitch final. Dos eligieron el Vivero de Continuidades; uno eligió Cauce Vivo integrado con la superficie de Membrana. Los tres convergieron en anclas fijas, nombres visibles, una ruta recuperable y movimiento reducido.

La dirección elegida combina:

- La navegación por intención y tareas del **Vivero**.
- El foco actual y el rastro visible de **Cauce**.
- La superficie topográfica de **Membrana**, usada como lenguaje visual, no como sustituto de etiquetas.

## Modelo de interacción

La persona empieza por lo que quiere hacer, no por el nombre de una app. Inicio presenta tres anclas estables: **Encontrar**, **Crear** y **Continuar**. Un foco contextual central permite retomar el trabajo reciente. Encontrar y Crear abren opciones breves con nombres claros dentro de la misma escena. El acceso fijo **Apps** abre el catálogo completo, en páginas verticales, o el selector de ventanas abiertas. Ningún gesto oculto es necesario para descubrir funciones.

Las apps son herramientas que aparecen dentro de una tarea. Por ejemplo, `Encontrar → Archivos → contrato.pdf` abre el documento en Editor y conserva el punto de regreso. Una foto encontrada puede seguir disponible al pasar a Crear una nota. La ruta permanece legible y **Volver** deshace un paso; Inicio vuelve a las tres anclas.

## Composición para iPhone 6

- Una escena vertical, sin split view, panel lateral ni segunda fila fija de controles.
- Estado y hora en una línea superior compacta.
- Foco contextual y tres anclas con objetivos táctiles de al menos 48 × 48 puntos.
- Opciones etiquetadas que crecen bajo el ancla elegida; las demás conservan su sitio.
- Rastro y Volver siempre disponibles, sin tapar el contenido principal.
- Tipografía global ajustable, persistente y aplicada a todas las apps; el texto no depende del color ni de recordar posiciones.

## Lenguaje visual y rendimiento

El fondo es quieto. Curvas topográficas y filamentos 2D se tensan brevemente alrededor de la intención activa y vuelven a reposo. El estado se comunica también con texto y forma. No se usan blur, partículas ni simulación física. El compositor repinta solo la región afectada y detiene la animación cuando no hay interacción; el objetivo es mantenerse dentro del presupuesto de 16 ms por cuadro del A8.

## Primer criterio de validación

En una prueba sobre el iPhone 6, cuatro de cinco personas que no hayan visto el concepto deben poder, sin explicación previa, encontrar y abrir un documento, aumentar el tamaño global del texto y regresar al documento en menos de 30 segundos, sin perder su posición. El prototipo no se considera listo si la metáfora exige aprender un gesto secreto o si la actividad normal provoca animación continua.

## Límites conocidos

- Las sugerencias no pueden mover las anclas ni abrirse sin etiqueta; deben poder fijarse o desactivarse.
- La expansión local debe seguir siendo legible con el tamaño tipográfico más alto.
- La continuidad entre apps requiere pasar objetos y contexto de forma explícita; hasta que exista esa API, el concepto debe degradar a una ruta visible con apertura convencional.
