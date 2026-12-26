import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import ErrorBoundary from "./components/ErrorBoundary";
import { isPhone } from "./platform";
import "./styles.css";

const show = (Root: React.ComponentType) =>
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <ErrorBoundary>
        <Root />
      </ErrorBoundary>
    </React.StrictMode>,
  );

// The phone layout loads only on phones and tablets.
if (isPhone) import("./mobile/MobileApp").then((m) => show(m.default));
else show(App);
