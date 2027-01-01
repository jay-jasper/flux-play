import { Text, View } from "nsh";
import { toast } from "../stores/app";
import { comicOpening } from "../stores/comic";
import { glass } from "../ui/glass";
import { Spinner } from "../ui/kit";

export function Toasts() {
  return (
    // Over the comic, the wallpaper and the palette, under the disguise, which hides everything.
    <View testID="toasts" style={{ position: "absolute", left: 0, right: 0, bottom: 92, alignItems: "center", gap: 8, pointerEvents: "none", zIndex: 96 }}>
      {comicOpening() ? (
        <View class="flex-row items-center" style={{ ...glass("sheet"), borderRadius: 999, paddingHorizontal: 20, height: 44, gap: 10 }}>
          <Spinner />
          <Text class="text-foreground text-[13px]" accessibilityLiveRegion="polite">正在打开漫画</Text>
        </View>
      ) : null}
      {toast() ? (
        <View style={{ ...glass("sheet"), borderRadius: 999, paddingHorizontal: 20, paddingVertical: 12, maxWidth: 520 }}>
          <Text class="text-foreground text-[13px]" accessibilityLiveRegion="polite">
            {toast()!.text}
          </Text>
        </View>
      ) : null}
    </View>
  );
}
