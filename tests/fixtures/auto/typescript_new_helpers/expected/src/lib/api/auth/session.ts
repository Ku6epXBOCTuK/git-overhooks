import type { AuthState } from "$lib/api/auth/state";

export function sessionUsername(auth: AuthState): string | null {
	if (auth.mode !== "required" || auth.session === null) return null;
	return auth.session.username;
}


export async function fetchAuthState(): Promise<AuthState> {
	return unwrap<AuthState>(await client.GET(apiPath("auth/state")));
}