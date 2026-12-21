// src/genui/ScreenSlots.tsx
import type { ComposedScreen } from "./composer";

export interface SlotLayout {
  main: string;
  side: string;
  bottom: string;
  inspector: string;
}

export function ScreenSlots({
  slots,
  layout,
}: {
  slots: ComposedScreen;
  layout: SlotLayout;
}) {
  return (
    <div className="grid h-full gap-4 overflow-auto p-4 [grid-template-areas:'main_side'_'bottom_bottom'_'inspector_inspector'] grid-cols-[2fr_1fr]">
      {(["main", "side", "bottom", "inspector"] as const).map((slot) =>
        slots[slot].length > 0 ? (
          <section
            key={slot}
            className={layout[slot]}
            style={{ gridArea: slot }}
            aria-label={`${slot} slot`}
          >
            {slots[slot].map((node, i) => (
              <div key={i}>{node}</div>
            ))}
          </section>
        ) : null,
      )}
    </div>
  );
}
