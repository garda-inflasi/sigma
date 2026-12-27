// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'sdk.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$AppEvent {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is AppEvent);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'AppEvent()';
}


}

/// @nodoc
class $AppEventCopyWith<$Res>  {
$AppEventCopyWith(AppEvent _, $Res Function(AppEvent) __);
}


/// Adds pattern-matching-related methods to [AppEvent].
extension AppEventPatterns on AppEvent {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( AppEvent_UpdateRequired value)?  updateRequired,TResult Function( AppEvent_SessionEnded value)?  sessionEnded,TResult Function( AppEvent_ActionRequired value)?  actionRequired,TResult Function( AppEvent_LocalDataLost value)?  localDataLost,TResult Function( AppEvent_ConnectionChanged value)?  connectionChanged,required TResult orElse(),}){
final _that = this;
switch (_that) {
case AppEvent_UpdateRequired() when updateRequired != null:
return updateRequired(_that);case AppEvent_SessionEnded() when sessionEnded != null:
return sessionEnded(_that);case AppEvent_ActionRequired() when actionRequired != null:
return actionRequired(_that);case AppEvent_LocalDataLost() when localDataLost != null:
return localDataLost(_that);case AppEvent_ConnectionChanged() when connectionChanged != null:
return connectionChanged(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( AppEvent_UpdateRequired value)  updateRequired,required TResult Function( AppEvent_SessionEnded value)  sessionEnded,required TResult Function( AppEvent_ActionRequired value)  actionRequired,required TResult Function( AppEvent_LocalDataLost value)  localDataLost,required TResult Function( AppEvent_ConnectionChanged value)  connectionChanged,}){
final _that = this;
switch (_that) {
case AppEvent_UpdateRequired():
return updateRequired(_that);case AppEvent_SessionEnded():
return sessionEnded(_that);case AppEvent_ActionRequired():
return actionRequired(_that);case AppEvent_LocalDataLost():
return localDataLost(_that);case AppEvent_ConnectionChanged():
return connectionChanged(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( AppEvent_UpdateRequired value)?  updateRequired,TResult? Function( AppEvent_SessionEnded value)?  sessionEnded,TResult? Function( AppEvent_ActionRequired value)?  actionRequired,TResult? Function( AppEvent_LocalDataLost value)?  localDataLost,TResult? Function( AppEvent_ConnectionChanged value)?  connectionChanged,}){
final _that = this;
switch (_that) {
case AppEvent_UpdateRequired() when updateRequired != null:
return updateRequired(_that);case AppEvent_SessionEnded() when sessionEnded != null:
return sessionEnded(_that);case AppEvent_ActionRequired() when actionRequired != null:
return actionRequired(_that);case AppEvent_LocalDataLost() when localDataLost != null:
return localDataLost(_that);case AppEvent_ConnectionChanged() when connectionChanged != null:
return connectionChanged(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  updateRequired,TResult Function()?  sessionEnded,TResult Function( RequiredAction field0)?  actionRequired,TResult Function()?  localDataLost,TResult Function( bool field0)?  connectionChanged,required TResult orElse(),}) {final _that = this;
switch (_that) {
case AppEvent_UpdateRequired() when updateRequired != null:
return updateRequired();case AppEvent_SessionEnded() when sessionEnded != null:
return sessionEnded();case AppEvent_ActionRequired() when actionRequired != null:
return actionRequired(_that.field0);case AppEvent_LocalDataLost() when localDataLost != null:
return localDataLost();case AppEvent_ConnectionChanged() when connectionChanged != null:
return connectionChanged(_that.field0);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  updateRequired,required TResult Function()  sessionEnded,required TResult Function( RequiredAction field0)  actionRequired,required TResult Function()  localDataLost,required TResult Function( bool field0)  connectionChanged,}) {final _that = this;
switch (_that) {
case AppEvent_UpdateRequired():
return updateRequired();case AppEvent_SessionEnded():
return sessionEnded();case AppEvent_ActionRequired():
return actionRequired(_that.field0);case AppEvent_LocalDataLost():
return localDataLost();case AppEvent_ConnectionChanged():
return connectionChanged(_that.field0);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  updateRequired,TResult? Function()?  sessionEnded,TResult? Function( RequiredAction field0)?  actionRequired,TResult? Function()?  localDataLost,TResult? Function( bool field0)?  connectionChanged,}) {final _that = this;
switch (_that) {
case AppEvent_UpdateRequired() when updateRequired != null:
return updateRequired();case AppEvent_SessionEnded() when sessionEnded != null:
return sessionEnded();case AppEvent_ActionRequired() when actionRequired != null:
return actionRequired(_that.field0);case AppEvent_LocalDataLost() when localDataLost != null:
return localDataLost();case AppEvent_ConnectionChanged() when connectionChanged != null:
return connectionChanged(_that.field0);case _:
  return null;

}
}

}

/// @nodoc


class AppEvent_UpdateRequired extends AppEvent {
  const AppEvent_UpdateRequired(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is AppEvent_UpdateRequired);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'AppEvent.updateRequired()';
}


}




/// @nodoc


class AppEvent_SessionEnded extends AppEvent {
  const AppEvent_SessionEnded(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is AppEvent_SessionEnded);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'AppEvent.sessionEnded()';
}


}




/// @nodoc


class AppEvent_ActionRequired extends AppEvent {
  const AppEvent_ActionRequired(this.field0): super._();
  

 final  RequiredAction field0;

/// Create a copy of AppEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$AppEvent_ActionRequiredCopyWith<AppEvent_ActionRequired> get copyWith => _$AppEvent_ActionRequiredCopyWithImpl<AppEvent_ActionRequired>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is AppEvent_ActionRequired&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'AppEvent.actionRequired(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $AppEvent_ActionRequiredCopyWith<$Res> implements $AppEventCopyWith<$Res> {
  factory $AppEvent_ActionRequiredCopyWith(AppEvent_ActionRequired value, $Res Function(AppEvent_ActionRequired) _then) = _$AppEvent_ActionRequiredCopyWithImpl;
@useResult
$Res call({
 RequiredAction field0
});




}
/// @nodoc
class _$AppEvent_ActionRequiredCopyWithImpl<$Res>
    implements $AppEvent_ActionRequiredCopyWith<$Res> {
  _$AppEvent_ActionRequiredCopyWithImpl(this._self, this._then);

  final AppEvent_ActionRequired _self;
  final $Res Function(AppEvent_ActionRequired) _then;

/// Create a copy of AppEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(AppEvent_ActionRequired(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as RequiredAction,
  ));
}


}

/// @nodoc


class AppEvent_LocalDataLost extends AppEvent {
  const AppEvent_LocalDataLost(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is AppEvent_LocalDataLost);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'AppEvent.localDataLost()';
}


}




/// @nodoc


class AppEvent_ConnectionChanged extends AppEvent {
  const AppEvent_ConnectionChanged(this.field0): super._();
  

 final  bool field0;

/// Create a copy of AppEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$AppEvent_ConnectionChangedCopyWith<AppEvent_ConnectionChanged> get copyWith => _$AppEvent_ConnectionChangedCopyWithImpl<AppEvent_ConnectionChanged>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is AppEvent_ConnectionChanged&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'AppEvent.connectionChanged(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $AppEvent_ConnectionChangedCopyWith<$Res> implements $AppEventCopyWith<$Res> {
  factory $AppEvent_ConnectionChangedCopyWith(AppEvent_ConnectionChanged value, $Res Function(AppEvent_ConnectionChanged) _then) = _$AppEvent_ConnectionChangedCopyWithImpl;
@useResult
$Res call({
 bool field0
});




}
/// @nodoc
class _$AppEvent_ConnectionChangedCopyWithImpl<$Res>
    implements $AppEvent_ConnectionChangedCopyWith<$Res> {
  _$AppEvent_ConnectionChangedCopyWithImpl(this._self, this._then);

  final AppEvent_ConnectionChanged _self;
  final $Res Function(AppEvent_ConnectionChanged) _then;

/// Create a copy of AppEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(AppEvent_ConnectionChanged(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

// dart format on
