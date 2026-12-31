import { Text, View } from "nsh";
import { toast } from "../stores/app";
import { glass } from "../ui/glass";

export function Toasts() {
  return (
    <View style={{ position: "absolute", left: 0, right: 0, bottom: 92, alignItems: "center", pointerEvents: "none" }}>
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
