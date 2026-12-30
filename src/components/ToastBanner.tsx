import { Text, View } from "nsh";
import { toastMessage } from "../stores/appStore";
import { glass } from "../styles/glass";

export function ToastBanner() {
  const msg = toastMessage();
  if (!msg) {
    return <View />;
  }

  const g = glass();

  return (
    <View
      style={{
        position: "absolute",
        top: 62,
        right: 22,
        paddingVertical: 8,
        paddingHorizontal: 14,
        borderRadius: 14,
        ...g.floatingDock,
      }}
    >
      <Text class="text-foreground" style={{ fontSize: 12, fontWeight: "600" }}>
        {msg}
      </Text>
    </View>
  );
}
