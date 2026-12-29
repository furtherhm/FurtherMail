import { createApp } from "vue";
import App from "./App.vue";
import "./style.css";
const theme = localStorage.getItem("furthermail-theme");
if (
  theme === "dark" ||
  (!theme && window.matchMedia("(prefers-color-scheme: dark)").matches)
)
  document.body.classList.add("dark");
createApp(App).mount("#app");
