import { Canvas, Path2D, View } from "nsh";

/** The QR code the engine drew as an SVG: one path of squares, drawn again here. */
export function QrCode(p: { svg: string; label: string }) {
  const side = () => Number(/viewBox="0 0 (\d+)/.exec(p.svg)?.[1] ?? 0);
  const squares = () => / d="([^"]+)"/.exec(p.svg)?.[1] ?? "";
  return (
    <View>
      {side() > 0 && squares() ? (
        <Canvas
          accessibilityLabel={p.label}
          style={{ width: 148, height: 148, borderRadius: 12, overflow: "hidden", backgroundColor: "#fff" }}
          draw={(cx, size) => {
            cx.scale(size.width / side(), size.height / side());
            cx.fillStyle = "#000";
            cx.fill(new Path2D(squares()));
          }}
        />
      ) : null}
    </View>
  );
}
