import { Text, View } from "nsh";
import { toastMessage } from "../stores/appStore";

export function ToastBanner() {
  const msg = toastMessage();
  if (!msg) {
    return <View />;
  }

  return (
    <View
      style={{
        position: "absolute",
        bottom: 58,
        right: 20,
        paddingVertical: 8,
        paddingHorizontal: 14,
        borderRadius: 10,
        borderWidth: 1,
      }}
      class="bg-popover border-border"
    >
      <Text class="text-foreground" style={{ fontSize: 12, fontWeight: "500" }}>
        {msg}
      </Text>
    </View>
  );
}
