/** The app.json field used by Expo's token exchange. */
export interface ExpoPushApp {
  extra: { eas: { projectId: string } };
}

export interface ExpoPushSubscription {
  apple?: { deviceToken: string; appId: string; installationId: string; environment?: 'development' | 'production' | null } | null;
  android?: { installationId: string; token: string; appId: string } | null;
}

export interface ExpoPushOptions {
  /**
   * APNs environment fallback used only when `subscription.apple.environment` is `null` or absent: `true` for APNs's
   * sandbox, `false` for production. Omit when the host supplies `environment`; passing a value that contradicts a
   * known `environment` throws `TypeError`. Ignored for Android tokens.
   */
  development?: boolean;
}

export declare function getExpoPushTokenAsync(subscription: ExpoPushSubscription, app: ExpoPushApp, options?: ExpoPushOptions): Promise<{ type: 'expo'; data: string }>;
