// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'error.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$ErrorAction {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is ErrorAction);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'ErrorAction()';
}


}

/// @nodoc
class $ErrorActionCopyWith<$Res>  {
$ErrorActionCopyWith(ErrorAction _, $Res Function(ErrorAction) __);
}


/// Adds pattern-matching-related methods to [ErrorAction].
extension ErrorActionPatterns on ErrorAction {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( ErrorAction_RefreshSession value)?  refreshSession,TResult Function( ErrorAction_Retry value)?  retry,TResult Function( ErrorAction_OpenScreen value)?  openScreen,TResult Function( ErrorAction_ShowMessage value)?  showMessage,required TResult orElse(),}){
final _that = this;
switch (_that) {
case ErrorAction_RefreshSession() when refreshSession != null:
return refreshSession(_that);case ErrorAction_Retry() when retry != null:
return retry(_that);case ErrorAction_OpenScreen() when openScreen != null:
return openScreen(_that);case ErrorAction_ShowMessage() when showMessage != null:
return showMessage(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( ErrorAction_RefreshSession value)  refreshSession,required TResult Function( ErrorAction_Retry value)  retry,required TResult Function( ErrorAction_OpenScreen value)  openScreen,required TResult Function( ErrorAction_ShowMessage value)  showMessage,}){
final _that = this;
switch (_that) {
case ErrorAction_RefreshSession():
return refreshSession(_that);case ErrorAction_Retry():
return retry(_that);case ErrorAction_OpenScreen():
return openScreen(_that);case ErrorAction_ShowMessage():
return showMessage(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( ErrorAction_RefreshSession value)?  refreshSession,TResult? Function( ErrorAction_Retry value)?  retry,TResult? Function( ErrorAction_OpenScreen value)?  openScreen,TResult? Function( ErrorAction_ShowMessage value)?  showMessage,}){
final _that = this;
switch (_that) {
case ErrorAction_RefreshSession() when refreshSession != null:
return refreshSession(_that);case ErrorAction_Retry() when retry != null:
return retry(_that);case ErrorAction_OpenScreen() when openScreen != null:
return openScreen(_that);case ErrorAction_ShowMessage() when showMessage != null:
return showMessage(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  refreshSession,TResult Function()?  retry,TResult Function( String field0)?  openScreen,TResult Function()?  showMessage,required TResult orElse(),}) {final _that = this;
switch (_that) {
case ErrorAction_RefreshSession() when refreshSession != null:
return refreshSession();case ErrorAction_Retry() when retry != null:
return retry();case ErrorAction_OpenScreen() when openScreen != null:
return openScreen(_that.field0);case ErrorAction_ShowMessage() when showMessage != null:
return showMessage();case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  refreshSession,required TResult Function()  retry,required TResult Function( String field0)  openScreen,required TResult Function()  showMessage,}) {final _that = this;
switch (_that) {
case ErrorAction_RefreshSession():
return refreshSession();case ErrorAction_Retry():
return retry();case ErrorAction_OpenScreen():
return openScreen(_that.field0);case ErrorAction_ShowMessage():
return showMessage();}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  refreshSession,TResult? Function()?  retry,TResult? Function( String field0)?  openScreen,TResult? Function()?  showMessage,}) {final _that = this;
switch (_that) {
case ErrorAction_RefreshSession() when refreshSession != null:
return refreshSession();case ErrorAction_Retry() when retry != null:
return retry();case ErrorAction_OpenScreen() when openScreen != null:
return openScreen(_that.field0);case ErrorAction_ShowMessage() when showMessage != null:
return showMessage();case _:
  return null;

}
}

}

/// @nodoc


class ErrorAction_RefreshSession extends ErrorAction {
  const ErrorAction_RefreshSession(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is ErrorAction_RefreshSession);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'ErrorAction.refreshSession()';
}


}




/// @nodoc


class ErrorAction_Retry extends ErrorAction {
  const ErrorAction_Retry(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is ErrorAction_Retry);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'ErrorAction.retry()';
}


}




/// @nodoc


class ErrorAction_OpenScreen extends ErrorAction {
  const ErrorAction_OpenScreen(this.field0): super._();
  

 final  String field0;

/// Create a copy of ErrorAction
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ErrorAction_OpenScreenCopyWith<ErrorAction_OpenScreen> get copyWith => _$ErrorAction_OpenScreenCopyWithImpl<ErrorAction_OpenScreen>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is ErrorAction_OpenScreen&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'ErrorAction.openScreen(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $ErrorAction_OpenScreenCopyWith<$Res> implements $ErrorActionCopyWith<$Res> {
  factory $ErrorAction_OpenScreenCopyWith(ErrorAction_OpenScreen value, $Res Function(ErrorAction_OpenScreen) _then) = _$ErrorAction_OpenScreenCopyWithImpl;
@useResult
$Res call({
 String field0
});




}
/// @nodoc
class _$ErrorAction_OpenScreenCopyWithImpl<$Res>
    implements $ErrorAction_OpenScreenCopyWith<$Res> {
  _$ErrorAction_OpenScreenCopyWithImpl(this._self, this._then);

  final ErrorAction_OpenScreen _self;
  final $Res Function(ErrorAction_OpenScreen) _then;

/// Create a copy of ErrorAction
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(ErrorAction_OpenScreen(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class ErrorAction_ShowMessage extends ErrorAction {
  const ErrorAction_ShowMessage(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is ErrorAction_ShowMessage);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'ErrorAction.showMessage()';
}


}




// dart format on
