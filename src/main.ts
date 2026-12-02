import { registerSW } from "virtual:pwa-register";
import { mountApp } from "./ui/app";

mountApp(document.getElementById("app")!);
registerSW({ immediate: true });
