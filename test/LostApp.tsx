import { fake } from "./fakeEngine";

fake.storageWarning = () => JSON.stringify({ ok: true, data: "打不开保存的数据，这次的记录不会留下", error: null });
void import("../App");
