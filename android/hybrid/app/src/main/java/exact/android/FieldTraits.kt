package exact.android

import android.text.InputType
import android.view.View
import android.view.inputmethod.EditorInfo

internal const val CORRECTION_OFF_BIT = 1 shl 15
internal const val SPELLING_OFF_BIT = 1 shl 16
internal const val SECURE_BIT = 1 shl 17

internal fun applyInputType(binding: ExactFieldHost.FieldBinding, hints: Int) {
    val edit = binding.view
    val cap = hints and 0x7
    val keyboard = (hints ushr 3) and 0x7
    val corrOff = (hints and CORRECTION_OFF_BIT) != 0
    val spellOff = (hints and SPELLING_OFF_BIT) != 0
    val secure = (hints and SECURE_BIT) != 0

    edit.showSoftInputOnFocus = !binding.isReadonly && keyboard != 1

    var inputType: Int = if (secure) {
        if (keyboard == 2) {
            InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_VARIATION_PASSWORD
        } else {
            InputType.TYPE_CLASS_TEXT or
                InputType.TYPE_TEXT_VARIATION_PASSWORD or
                InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        }
    } else {
        when (keyboard) {
            2 -> InputType.TYPE_CLASS_NUMBER
            3 -> InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL
            4 -> InputType.TYPE_CLASS_PHONE
            5 -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS
            6 -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
            else -> InputType.TYPE_CLASS_TEXT
        }
    }
    val isTextClass = (inputType and InputType.TYPE_MASK_CLASS) == InputType.TYPE_CLASS_TEXT
    if (isTextClass && !secure) {
        if (keyboard != 5 && keyboard != 6) {
            inputType = inputType or when (cap) {
                1 -> InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
                2 -> InputType.TYPE_TEXT_FLAG_CAP_WORDS
                3 -> InputType.TYPE_TEXT_FLAG_CAP_CHARACTERS
                else -> 0
            }
        }
        if (corrOff || spellOff) {
            inputType = inputType or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        }
        if (binding.isMultiline) {
            inputType = inputType or InputType.TYPE_TEXT_FLAG_MULTI_LINE
        }
    }

    if (edit.inputType != inputType) {
        val savedTypeface = edit.typeface
        val selStart = edit.selectionStart
        val selEnd = edit.selectionEnd
        binding.suppressWatch = true
        try {
            edit.inputType = inputType
            if (savedTypeface != null) edit.typeface = savedTypeface
            if (selStart >= 0 && selEnd >= 0) edit.restoreSelection(selStart, selEnd)
        } finally {
            binding.suppressWatch = false
        }
    }
}

internal fun applyImeAndAutofill(binding: ExactFieldHost.FieldBinding, hints: Int) {
    val edit = binding.view
    val returnKey = (hints ushr 6) and 0x7
    val content = (hints ushr 9) and 0x3F
    val corrOff = (hints and CORRECTION_OFF_BIT) != 0
    val spellOff = (hints and SPELLING_OFF_BIT) != 0
    val secure = (hints and SECURE_BIT) != 0

    val action = when (returnKey) {
        1 -> EditorInfo.IME_ACTION_DONE
        2 -> EditorInfo.IME_ACTION_GO
        3 -> EditorInfo.IME_ACTION_NEXT
        4 -> EditorInfo.IME_ACTION_SEARCH
        5 -> EditorInfo.IME_ACTION_SEND
        else -> EditorInfo.IME_ACTION_UNSPECIFIED
    }
    var ime = action or EditorInfo.IME_FLAG_NO_EXTRACT_UI
    if (secure) ime = ime or EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
    if (edit.imeOptions != ime) {
        edit.imeOptions = ime
    }

    val autofillHint = when (content) {
        1 -> View.AUTOFILL_HINT_NAME
        10 -> View.AUTOFILL_HINT_USERNAME
        11, 12 -> View.AUTOFILL_HINT_PASSWORD
        13 -> "smsOTPCode"
        14 -> View.AUTOFILL_HINT_POSTAL_ADDRESS
        21 -> View.AUTOFILL_HINT_POSTAL_CODE
        36 -> View.AUTOFILL_HINT_PHONE
        37 -> View.AUTOFILL_HINT_EMAIL_ADDRESS
        else -> null
    }
    if (autofillHint != null) {
        edit.importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_YES
        edit.setAutofillHints(autofillHint)
    } else if (content == 0 && corrOff && spellOff) {
        edit.importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
        edit.setAutofillHints()
    } else {
        edit.importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_AUTO
        edit.setAutofillHints()
    }
}
