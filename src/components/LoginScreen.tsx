import { useEffect, useState, type FormEvent } from "react";

import { api, errorText } from "../api";
import type { ServerSummary } from "../types";
import { ChatIcon, EyeIcon, EyeOffIcon, LockIcon } from "./Icons";

interface LoginScreenProps {
  onLogin: (server: string, username: string, password: string) => Promise<void>;
  onSignUp: (
    server: string,
    username: string,
    password: string,
    displayName: string,
    inviteCode: string,
  ) => Promise<void>;
}

type Mode = "signin" | "signup";

const SERVER_KEY = "relay.server";

function rememberedServer(): string {
  try {
    return window.localStorage.getItem(SERVER_KEY) ?? "";
  } catch {
    return "";
  }
}

export default function LoginScreen({ onLogin, onSignUp }: LoginScreenProps) {
  const [mode, setMode] = useState<Mode>("signin");
  const [server, setServer] = useState(rememberedServer);
  const [summary, setSummary] = useState<ServerSummary | null>(null);
  const [username, setUsername] = useState("");
  const [displayName, setDisplayName] = useState("");
  const [inviteCode, setInviteCode] = useState("");
  const [password, setPassword] = useState("");
  const [showPassword, setShowPassword] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Ask the server what it is (name, whether accounts can be created) a moment
  // after the address stops changing.
  useEffect(() => {
    setSummary(null);
    const address = server.trim();
    if (address.length < 4) return;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      api
        .serverSummary(address)
        .then((info) => {
          if (!cancelled) setSummary(info);
        })
        .catch(() => undefined);
    }, 600);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [server]);

  const registration = summary?.registration ?? "invite";
  const canSignUp = registration !== "closed";
  const needsInvite = registration === "invite";

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy) return;
    setError(null);
    setBusy(true);
    try {
      const address = server.trim();
      if (mode === "signup") {
        await onSignUp(address, username.trim(), password, displayName.trim(), inviteCode.trim());
      } else {
        await onLogin(address, username.trim(), password);
      }
      try {
        window.localStorage.setItem(SERVER_KEY, address);
      } catch {
        /* remembering the address is only a convenience */
      }
    } catch (authError) {
      setError(errorText(authError));
    } finally {
      setBusy(false);
    }
  }

  const signup = mode === "signup";

  return (
    <div className="login-screen">
      <div className="login-aurora" aria-hidden="true" />
      <section className="login-hero">
        <div className="brand-mark">
          <ChatIcon size={34} />
        </div>
        <h1 className="login-brand">Relay</h1>
        <p className="login-tagline">
          Chat on a server you own, in a fast app that feels like home.
        </p>
        <ul className="login-points">
          <li>
            <span className="point-dot" />
            Spaces, rooms and direct messages
          </li>
          <li>
            <span className="point-dot" />
            Replies, edits, voice memos, photos and video
          </li>
          <li>
            <span className="point-dot" />
            One app for Linux, Windows, iPhone and Android
          </li>
        </ul>
        <p className="login-footnote">Your server, your data, your account.</p>
      </section>

      <section className="login-card-wrap">
        <form className="login-card" onSubmit={handleSubmit}>
          <div className="login-card-head">
            <h2>{signup ? "Create your account" : "Welcome back"}</h2>
            <p>
              {summary
                ? `Connected to ${summary.name}.`
                : signup
                  ? "Join a Relay server."
                  : "Sign in to your Relay server."}
            </p>
          </div>

          <label className="field">
            <span className="field-label">Server address</span>
            <input
              className="input"
              type="text"
              inputMode="url"
              name="server"
              value={server}
              onChange={(event) => setServer(event.target.value)}
              placeholder="chat.example.com"
              autoCapitalize="none"
              autoCorrect="off"
              spellCheck={false}
              required
              disabled={busy}
            />
          </label>

          <label className="field">
            <span className="field-label">Username</span>
            <input
              className="input"
              type="text"
              name="username"
              value={username}
              onChange={(event) => setUsername(event.target.value)}
              placeholder="alice"
              autoCapitalize="none"
              autoCorrect="off"
              spellCheck={false}
              autoComplete="username"
              required
              disabled={busy}
            />
          </label>

          {signup ? (
            <label className="field">
              <span className="field-label">Display name (optional)</span>
              <input
                className="input"
                type="text"
                name="displayName"
                value={displayName}
                onChange={(event) => setDisplayName(event.target.value)}
                placeholder="Alice"
                autoComplete="nickname"
                disabled={busy}
              />
            </label>
          ) : null}

          <label className="field">
            <span className="field-label">Password</span>
            <div className="input-with-button">
              <input
                className="input"
                type={showPassword ? "text" : "password"}
                name="password"
                value={password}
                onChange={(event) => setPassword(event.target.value)}
                placeholder={signup ? "At least 8 characters" : "Your password"}
                autoComplete={signup ? "new-password" : "current-password"}
                minLength={signup ? 8 : undefined}
                required
                disabled={busy}
              />
              <button
                className="input-icon-button"
                type="button"
                onClick={() => setShowPassword((visible) => !visible)}
                aria-label={showPassword ? "Hide password" : "Show password"}
                title={showPassword ? "Hide password" : "Show password"}
                disabled={busy}
              >
                {showPassword ? <EyeOffIcon size={18} /> : <EyeIcon size={18} />}
              </button>
            </div>
          </label>

          {signup && needsInvite ? (
            <label className="field">
              <span className="field-label">Invite code</span>
              <input
                className="input"
                type="text"
                name="inviteCode"
                value={inviteCode}
                onChange={(event) => setInviteCode(event.target.value)}
                placeholder="From the server owner"
                autoCapitalize="none"
                autoCorrect="off"
                spellCheck={false}
                required
                disabled={busy}
              />
            </label>
          ) : null}

          {error ? (
            <div className="form-error" role="alert">
              {error}
            </div>
          ) : null}

          <button className="btn btn-primary btn-block btn-large" type="submit" disabled={busy}>
            {busy ? (
              <>
                <span className="spinner spinner-small" /> {signup ? "Creating account…" : "Signing in…"}
              </>
            ) : signup ? (
              "Create account"
            ) : (
              "Sign in"
            )}
          </button>

          {canSignUp || signup ? (
            <button
              type="button"
              className="link-btn login-switch"
              onClick={() => {
                setMode(signup ? "signin" : "signup");
                setError(null);
              }}
              disabled={busy}
            >
              {signup ? "I already have an account" : "Create an account"}
            </button>
          ) : (
            <p className="login-privacy">This server is not accepting new accounts.</p>
          )}

          <p className="login-privacy">
            <LockIcon size={14} />
            Your password goes only to your own server. Relay keeps your session on this device.
          </p>
        </form>
      </section>
    </div>
  );
}
