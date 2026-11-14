package com.bread.testing;

import android.app.Activity;
import android.graphics.Color;
import android.os.Bundle;
import android.text.InputType;
import android.view.Gravity;
import android.view.View;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;

/**
 * Minimal single-activity application used to validate the emulator harness.
 *
 * It deliberately has one of everything an automated UI test needs to touch:
 * a static label to assert on, a text field to type into, a button to tap,
 * and a result label whose text changes in response - so a test can prove
 * that input actually reached the app.
 */
public class MainActivity extends Activity implements View.OnClickListener {

    /** Prefix of the result label. The test asserts on the full string. */
    public static final String RESULT_PREFIX = "RESULT:";

    private EditText input;
    private TextView result;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setGravity(Gravity.CENTER_HORIZONTAL);
        root.setPadding(48, 64, 48, 48);
        root.setBackgroundColor(Color.WHITE);

        TextView title = new TextView(this);
        title.setId(R.id.title);
        title.setText("BREAD Test Harness");
        title.setTextSize(22);
        title.setGravity(Gravity.CENTER);
        title.setPadding(0, 0, 0, 48);
        root.addView(title);

        input = new EditText(this);
        input.setId(R.id.input_field);
        input.setHint("Enter text");
        input.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE);
        input.setSingleLine(false);
        root.addView(input);

        Button submit = new Button(this);
        submit.setId(R.id.submit_button);
        submit.setText("Submit");
        submit.setOnClickListener(this);
        root.addView(submit);

        result = new TextView(this);
        result.setId(R.id.result_text);
        result.setText(RESULT_PREFIX);
        result.setTextSize(18);
        result.setPadding(0, 48, 0, 0);
        root.addView(result);

        setContentView(root);
    }

    @Override
    public void onClick(View v) {
        String entered = input.getText().toString();
        result.setText(RESULT_PREFIX + entered);
    }
}
