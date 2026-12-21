package dev.rustyhome.feed;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import android.os.Bundle;
import android.text.InputType;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.Spinner;
import android.widget.Switch;
import android.widget.TextView;

import java.util.List;

/**
 * Companion settings: which sources are on, the subreddit list,
 * Wykop tags, and the refresh interval. Programmatic views, dark
 * theme matching the panel. Saving takes effect on the next panel
 * open / refresh; invalid names are reported, not silently kept.
 */
public final class SettingsActivity extends Activity {

    private Switch redditSwitch;
    private EditText subredditsEdit;
    private Switch wykopSwitch;
    private EditText wykopTagsEdit;
    private Spinner intervalSpinner;
    private TextView messageView;
    private EditText wykopKeyEdit, wykopSecretEdit, genericEdit, muteEdit;
    private Switch imagesSwitch;
    private Spinner wMikro, wNews, wReddit, wCustom;
    private static final int REQ_IMPORT_OPML = 41;
    private static final int REQ_EXPORT_OPML = 42;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        FeedSettings settings = FeedSettings.load(this);

        LinearLayout form = new LinearLayout(this);
        form.setOrientation(LinearLayout.VERTICAL);
        form.setBackgroundColor(FeedPanelView.COLOR_BG);
        int pad = dp(20);
        form.setPadding(pad, pad, pad, pad);

        form.addView(heading("rustyhome Feed settings"));

        redditSwitch = toggle("Reddit", settings.redditEnabled);
        form.addView(redditSwitch);
        form.addView(label("Subreddits (comma separated, max "
                + FeedSource.MAX_SUBREDDITS + ")"));
        subredditsEdit = edit(settings.subredditsRaw,
                "android, polska");
        form.addView(subredditsEdit);
        form.addView(note("Fetched as one combined public RSS request "
                + "(reddit.com/r/<sub>/.rss). No login, no API key. "
                + "Reddit rate-limits unauthenticated RSS hard, so "
                + "refreshes are spaced out locally."));

        wykopSwitch = toggle("Wykop", settings.wykopEnabled);
        form.addView(wykopSwitch);
        form.addView(label("Wykop tags (optional, comma separated, max "
                + FeedSource.MAX_TAGS + ")"));
        wykopTagsEdit = edit(settings.wykopTagsRaw, "technologia, polska");
        form.addView(wykopTagsEdit);
        form.addView(note("News: wykop.pl/rss/ (no key needed). "
                + "Mikroblog and tag streams have no RSS (verified "
                + "2026-12-21) and use the official Wykop API v3: "
                + "register your own application in the Wykop "
                + "developer panel and paste its app key/secret "
                + "below. They stay on this device; nothing is "
                + "bundled in the app. Mikroblog is preferred over "
                + "news and followed tags rank first."));
        form.addView(label("Wykop API app key"));
        wykopKeyEdit = edit(settings.wykopAppKey, "app key");
        form.addView(wykopKeyEdit);
        form.addView(label("Wykop API app secret"));
        wykopSecretEdit = edit(settings.wykopAppSecret, "app secret");
        wykopSecretEdit.setInputType(InputType.TYPE_CLASS_TEXT
                | InputType.TYPE_TEXT_VARIATION_PASSWORD);
        form.addView(wykopSecretEdit);

        form.addView(heading("More sources"));
        form.addView(label("Custom RSS / Atom / JSON Feed URLs "
                + "(one per line, https only)"));
        genericEdit = edit(settings.genericUrlsRaw, "https://example.com/feed.xml");
        form.addView(genericEdit);
        LinearLayout opmlRow = new LinearLayout(this);
        opmlRow.setOrientation(LinearLayout.HORIZONTAL);
        Button importOpml = new Button(this);
        importOpml.setText("Import OPML");
        importOpml.setOnClickListener(new View.OnClickListener() {
            @Override public void onClick(View v) {
                Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                i.addCategory(Intent.CATEGORY_OPENABLE);
                i.setType("*/*");
                startActivityForResult(i, REQ_IMPORT_OPML);
            }
        });
        opmlRow.addView(importOpml);
        Button exportOpml = new Button(this);
        exportOpml.setText("Export OPML");
        exportOpml.setOnClickListener(new View.OnClickListener() {
            @Override public void onClick(View v) {
                Intent i = new Intent(Intent.ACTION_CREATE_DOCUMENT);
                i.addCategory(Intent.CATEGORY_OPENABLE);
                i.setType("text/x-opml");
                i.putExtra(Intent.EXTRA_TITLE, "rustyfeed.opml");
                startActivityForResult(i, REQ_EXPORT_OPML);
            }
        });
        opmlRow.addView(exportOpml);
        form.addView(opmlRow);

        form.addView(heading("Ranking"));
        form.addView(label("Mute words (comma separated)"));
        muteEdit = edit(settings.muteWordsRaw, "spoiler, reklama");
        form.addView(muteEdit);
        wMikro = weightSpinner(form, "Mikroblog weight", settings.weightMikroblog);
        wNews = weightSpinner(form, "News weight", settings.weightNews);
        wReddit = weightSpinner(form, "Reddit weight", settings.weightReddit);
        wCustom = weightSpinner(form, "Custom feeds weight", settings.weightCustom);
        imagesSwitch = toggle("Show images (off = faster, less data)",
                settings.imagesEnabled);
        form.addView(imagesSwitch);

        form.addView(label("Refresh interval (only while the panel "
                + "or app is opened; nothing polls in the background)"));
        intervalSpinner = new Spinner(this);
        String[] labels = new String[FeedSettings.INTERVAL_CHOICES.length];
        int selected = 0;
        for (int i = 0; i < labels.length; i++) {
            int minutes = FeedSettings.INTERVAL_CHOICES[i];
            labels[i] = minutes == 0 ? "Manual only"
                    : minutes < 60 ? minutes + " minutes"
                    : (minutes / 60) + (minutes == 60 ? " hour" : " hours");
            if (minutes == settings.intervalMinutes) selected = i;
        }
        ArrayAdapter<String> adapter = new ArrayAdapter<>(
                this, android.R.layout.simple_spinner_dropdown_item, labels);
        intervalSpinner.setAdapter(adapter);
        intervalSpinner.setSelection(selected);
        form.addView(intervalSpinner);

        messageView = note("");
        messageView.setTextColor(FeedPanelView.COLOR_ERROR);
        form.addView(messageView);

        Button save = new Button(this);
        save.setText("Save");
        save.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                save();
            }
        });
        LinearLayout.LayoutParams saveParams = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT);
        saveParams.topMargin = dp(16);
        form.addView(save, saveParams);

        form.addView(note("Privacy: this companion is the only rustyhome "
                + "app with the INTERNET permission, and it uses it "
                + "solely to fetch the feeds above. No accounts, no "
                + "tracking, no ads, no third-party code. Items are "
                + "cached on-device for offline reading; tapping an "
                + "item opens it in your browser."));

        ScrollView scroll = new ScrollView(this);
        scroll.setBackgroundColor(FeedPanelView.COLOR_BG);
        scroll.addView(form);
        setContentView(scroll);
    }

    private void save() {
        String subsRaw = subredditsEdit.getText().toString();
        String tagsRaw = wykopTagsEdit.getText().toString();
        List<String> badSubs = FeedSource.invalidEntries(subsRaw, true);
        List<String> badTags = FeedSource.invalidEntries(tagsRaw, false);
        if (!badSubs.isEmpty() || !badTags.isEmpty()) {
            StringBuilder msg = new StringBuilder("Invalid names: ");
            for (String bad : badSubs) msg.append(bad).append(' ');
            for (String bad : badTags) msg.append(bad).append(' ');
            msg.append("\nSubreddits: letters, digits, underscore. "
                    + "Tags may also use Polish letters.");
            messageView.setText(msg.toString());
            return;
        }
        FeedSettings settings = FeedSettings.load(this);
        settings.redditEnabled = redditSwitch.isChecked();
        settings.subredditsRaw = subsRaw.trim();
        settings.wykopEnabled = wykopSwitch.isChecked();
        settings.wykopTagsRaw = tagsRaw.trim();
        int index = intervalSpinner.getSelectedItemPosition();
        settings.intervalMinutes = FeedSettings.INTERVAL_CHOICES[index];
        settings.wykopAppKey = wykopKeyEdit.getText().toString().trim();
        settings.wykopAppSecret = wykopSecretEdit.getText().toString().trim();
        settings.genericUrlsRaw = genericEdit.getText().toString().trim();
        settings.muteWordsRaw = muteEdit.getText().toString().trim();
        settings.imagesEnabled = imagesSwitch.isChecked();
        settings.weightMikroblog = wMikro.getSelectedItemPosition();
        settings.weightNews = wNews.getSelectedItemPosition();
        settings.weightReddit = wReddit.getSelectedItemPosition();
        settings.weightCustom = wCustom.getSelectedItemPosition();
        settings.onboarded = true;
        settings.save(this);
        FeedEngine.get(this).refresh(true);
        finish();
    }

    private Spinner weightSpinner(LinearLayout form, String label, int selected) {
        form.addView(label(label));
        Spinner spinner = new Spinner(this);
        spinner.setAdapter(new ArrayAdapter<>(this,
                android.R.layout.simple_spinner_dropdown_item,
                new String[]{"Low", "Normal", "High"}));
        spinner.setSelection(Math.max(0, Math.min(2, selected)));
        form.addView(spinner);
        return spinner;
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (resultCode != RESULT_OK || data == null || data.getData() == null) return;
        Uri uri = data.getData();
        try {
            if (requestCode == REQ_IMPORT_OPML) {
                InputStream in = getContentResolver().openInputStream(uri);
                java.io.ByteArrayOutputStream out = new java.io.ByteArrayOutputStream();
                byte[] buf = new byte[8192]; int n;
                while (in != null && (n = in.read(buf)) >= 0) {
                    out.write(buf, 0, n);
                    if (out.size() > 2 * 1024 * 1024) break;
                }
                if (in != null) in.close();
                java.util.List<String> urls = Opml.parse(
                        new String(out.toByteArray(), StandardCharsets.UTF_8));
                String existing = genericEdit.getText().toString().trim();
                StringBuilder merged = new StringBuilder(existing);
                for (String url : urls) {
                    if (!existing.contains(url)) {
                        if (merged.length() > 0) merged.append("\n");
                        merged.append(url);
                    }
                }
                genericEdit.setText(merged.toString());
                messageView.setText("Imported " + urls.size() + " feeds — tap Save.");
            } else if (requestCode == REQ_EXPORT_OPML) {
                OutputStream out = getContentResolver().openOutputStream(uri);
                if (out != null) {
                    out.write(Opml.generate(
                            FeedSource.parseUrls(genericEdit.getText().toString()),
                            "rustyfeed").getBytes(StandardCharsets.UTF_8));
                    out.close();
                    messageView.setText("OPML exported.");
                }
            }
        } catch (Exception e) {
            messageView.setText("OPML failed: " + e.getMessage());
        }
    }

    private TextView heading(String text) {
        TextView view = new TextView(this);
        view.setText(text);
        view.setTextColor(FeedPanelView.COLOR_TEXT);
        view.setTextSize(20);
        view.setPadding(0, 0, 0, dp(16));
        return view;
    }

    private TextView label(String text) {
        TextView view = new TextView(this);
        view.setText(text);
        view.setTextColor(FeedPanelView.COLOR_TEXT);
        view.setTextSize(14);
        view.setPadding(0, dp(14), 0, dp(4));
        return view;
    }

    private TextView note(String text) {
        TextView view = new TextView(this);
        view.setText(text);
        view.setTextColor(FeedPanelView.COLOR_MUTED);
        view.setTextSize(12);
        view.setPadding(0, dp(6), 0, dp(6));
        return view;
    }

    private Switch toggle(String text, boolean checked) {
        Switch view = new Switch(this);
        view.setText(text);
        view.setTextColor(FeedPanelView.COLOR_TEXT);
        view.setTextSize(16);
        view.setChecked(checked);
        view.setPadding(0, dp(12), 0, 0);
        return view;
    }

    private EditText edit(String value, String hint) {
        EditText view = new EditText(this);
        view.setText(value);
        view.setHint(hint);
        view.setTextColor(FeedPanelView.COLOR_TEXT);
        view.setHintTextColor(FeedPanelView.COLOR_MUTED);
        view.setInputType(InputType.TYPE_CLASS_TEXT
                | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        view.setSingleLine(false);
        return view;
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }
}
