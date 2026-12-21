package dev.rustyhome.feed;

import android.app.Service;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.os.Binder;
import android.os.Bundle;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.Message;
import android.os.Messenger;
import android.os.RemoteException;

/**
 * MCP-shaped local agent interface (ontology spec v1, §10),
 * mirroring rustyhome's agent service: exported bound service,
 * Messenger IPC, JSON-RPC 2.0 request in Bundle "json" (64 KiB
 * cap), reply what=2. Caller identity comes from the Binder
 * sending uid, never from the body; Rust runs the publish gate
 * (schema + semantic validation, dedupe, expiry, quotas,
 * provenance, auto+quarantine approval by default).
 *
 * Methods: agent.describe, feed.validate_item,
 * feed.publish_item, feed.update_item, feed.retract_item,
 * feed.search_existing, feed.publish_skeleton, resources/read,
 * prompts/get. File bundles (.rf.json) import via Settings.
 */
public final class AgentService extends Service {

    private static final int MAX_REQUEST_BYTES = 64 * 1024;
    private final Messenger messenger =
            new Messenger(new Handler(Looper.getMainLooper(), this::handle));

    @Override
    public IBinder onBind(Intent intent) {
        FeedBridge.init(this);
        return messenger.getBinder();
    }

    private boolean handle(Message msg) {
        if (msg.what != 1 || msg.replyTo == null) return false;
        Bundle data = msg.getData();
        String json = data == null ? null : data.getString("json");
        String response;
        if (json == null || json.length() > MAX_REQUEST_BYTES) {
            response = "{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":"
                    + "{\"code\":-32600,\"message\":\"request missing or over 64 KiB\"}}";
        } else {
            int uid = Binder.getCallingUid();
            String caller = "uid:" + uid;
            String[] packages = getPackageManager().getPackagesForUid(uid);
            if (packages != null && packages.length > 0) caller = packages[0];
            response = FeedBridge.agentCall(json, caller);
        }
        Message reply = Message.obtain(null, 2);
        Bundle out = new Bundle();
        out.putString("json", response);
        reply.setData(out);
        try {
            msg.replyTo.send(reply);
        } catch (RemoteException ignored) {
            // Caller went away; the audit log in Rust still records it.
        }
        return true;
    }
}
